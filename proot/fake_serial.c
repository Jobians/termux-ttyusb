/* PRoot extension: serial control lines for the bridge's virtual port.
 * GPL-2.0-or-later, like PRoot. */
#include <errno.h>
#include <fcntl.h>
#include <stdbool.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/file.h>
#include <sys/ioctl.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/un.h>
#include <talloc.h>
#include <unistd.h>

#include "extension/extension.h"
#include "syscall/sysnum.h"
#include "tracee/mem.h"
#include "tracee/reg.h"
#include "tracee/tracee.h"

/* One adapter, so one line state for all traced processes */
static int lines = TIOCM_DTR | TIOCM_RTS;
static unsigned int custom_speed;

/* The termios2 ABI, spelled out to keep clear of <asm/termbits.h> */
#define FAKE_TCGETS2  0x802c542aU
#define FAKE_TCSETS2  0x402c542bU
#define FAKE_TCSETSW2 0x402c542cU
#define FAKE_TCSETSF2 0x402c542dU
#define SPEED_MASK    0010017	/* CBAUD */
#define SPEED_OTHER   0010000	/* BOTHER */

struct fake_termios2 {
	unsigned int iflag, oflag, cflag, lflag;
	unsigned char line, cc[19];
	unsigned int ispeed, ospeed;
};

static bool is_fake(const Tracee *tracee, int fd)
{
	const char *port = getenv("FAKE_TTY");
	char link[64];
	struct stat a, b;

	snprintf(link, sizeof link, "/proc/%d/fd/%d", tracee->pid, fd);
	return port && !stat(link, &a) && !stat(port, &b)
		&& S_ISCHR(a.st_mode) && a.st_rdev == b.st_rdev;
}

/* Commands: L = DTR (1) and RTS (2), B = break on/off, S = custom speed */
static void notify(char command, unsigned int value)
{
	const char *path = getenv("TTYUSB_SOCKET");
	struct sockaddr_un sa;
	struct timeval wait = { 2, 0 };
	char msg[16], ack;
	int n, s;

	if (!path || strlen(path) >= sizeof sa.sun_path) {
		fprintf(stderr, "fake_serial: TTYUSB_SOCKET is unset or too long\n");
		return;
	}
	memset(&sa, 0, sizeof sa);
	sa.sun_family = AF_UNIX;
	strcpy(sa.sun_path, path);
	if (value > 9999999)
		value = 9999999;
	n = snprintf(msg, sizeof msg, "%c%07u\n", command, value);

	s = socket(AF_UNIX, SOCK_STREAM | SOCK_CLOEXEC, 0);
	if (s >= 0)
		setsockopt(s, SOL_SOCKET, SO_RCVTIMEO, &wait, sizeof wait);
	if (s < 0 || connect(s, (struct sockaddr *)&sa, sizeof sa)
	    || send(s, msg, n, MSG_NOSIGNAL) != n
	    || recv(s, &ack, 1, 0) != 1)
		fprintf(stderr, "fake_serial: bridge request failed\n");
	if (s >= 0)
		close(s);
}

/* Pauses every traced process, so the length is capped */
static void send_break(unsigned int ms)
{
	notify('B', 1);
	usleep((ms > 5000 ? 5000 : ms) * 1000);
	notify('B', 0);
}

static unsigned int speed_of(unsigned int cflag)
{
	static const unsigned int low[] = {
		0, 50, 75, 110, 134, 150, 200, 300, 600, 1200, 1800,
		2400, 4800, 9600, 19200, 38400 };
	static const unsigned int high[] = {
		57600, 115200, 230400, 460800, 500000, 576000, 921600,
		1000000, 1152000, 1500000, 2000000, 2500000, 3000000,
		3500000, 4000000 };
	unsigned int code = cflag & SPEED_MASK;

	if (code == SPEED_OTHER)
		return custom_speed;
	return code < 16 ? low[code] : high[code - SPEED_OTHER - 1];
}

static int get_termios2(Tracee *tracee, word_t addr)
{
	struct fake_termios2 t;
	int fd, status;

	memset(&t, 0, sizeof t);
	fd = open(getenv("FAKE_TTY"), O_RDWR | O_NOCTTY | O_NONBLOCK | O_CLOEXEC);
	if (fd < 0)
		return -errno;
	/* TCGETS is allowed and fills everything except the two speeds */
	status = ioctl(fd, TCGETS, &t) < 0 ? -errno : 0;
	close(fd);
	if (status < 0)
		return status;
	t.ispeed = t.ospeed = speed_of(t.cflag);
	status = write_data(tracee, addr, &t, sizeof t);
	return status < 0 ? status : 1;
}

/* Turns the call into its allowed termios form, which the kernel runs */
static int set_termios2(Tracee *tracee, word_t addr, word_t plain)
{
	struct fake_termios2 t;
	int status;

	status = read_data(tracee, &t, addr, sizeof t);
	if (status < 0)
		return status;
	if ((t.cflag & SPEED_MASK) == SPEED_OTHER) {
		custom_speed = t.ospeed;
		notify('S', custom_speed);
	}
	poke_reg(tracee, SYSARG_2, plain);
	return 0;
}

/* Android 11 and older may refuse TCSETSF to apps: flush the input, then
 * let the kernel run TCSETSW */
static void flush_input(Tracee *tracee)
{
	int fd = open(getenv("FAKE_TTY"), O_RDWR | O_NOCTTY | O_NONBLOCK | O_CLOEXEC);

	if (fd < 0 || ioctl(fd, TCFLSH, 0 /* TCIFLUSH */) < 0)
		fprintf(stderr, "fake_serial: cannot flush input\n");
	if (fd >= 0)
		close(fd);
}

/* Returns 1 if handled, 0 to let the kernel run it, -errno on error */
static int emulate(Tracee *tracee)
{
	Sysnum num = get_sysnum(tracee, ORIGINAL);
	unsigned int request;
	word_t addr;
	int value, status;

	if (num != PR_ioctl && num != PR_flock)
		return 0;
	if (!is_fake(tracee, (int) peek_reg(tracee, CURRENT, SYSARG_1)))
		return 0;
	if (num == PR_flock)
		return 1;

	/* ORIGINAL: PRoot may already have rewritten TCGETS2 and friends */
	request = (unsigned int) peek_reg(tracee, ORIGINAL, SYSARG_2);
	addr = peek_reg(tracee, CURRENT, SYSARG_3);	/* or a plain number */

	switch (request) {
	/* Accepted but not enforced. Kept from the kernel so that the flag
	 * cannot stick to the pty, which the bridge holds open. */
	case TIOCEXCL:
	case TIOCNXCL:
	/* Flow control is accepted but not done */
	case TCXONC:
		return 1;
	case TCSBRK:
		/* non-zero is tcdrain(): return at once */
		if ((int) addr == 0)
			send_break(250);
		return 1;
	case TCSBRKP:
		/* in tenths of a second */
		send_break((int) addr > 0 ? ((int) addr > 50 ? 50 : (int) addr) * 100 : 250);
		return 1;
	case TIOCSBRK:
		notify('B', 1);
		return 1;
	case TIOCCBRK:
		notify('B', 0);
		return 1;
	case FAKE_TCGETS2:
		return get_termios2(tracee, addr);
	case FAKE_TCSETS2:
		return set_termios2(tracee, addr, TCSETS);
	case FAKE_TCSETSW2:
		return set_termios2(tracee, addr, TCSETSW);
	case FAKE_TCSETSF2:
		flush_input(tracee);
		return set_termios2(tracee, addr, TCSETSW);
	case TCSETSF:
		flush_input(tracee);
		poke_reg(tracee, SYSARG_2, TCSETSW);
		return 0;
	case TIOCMGET:
		status = write_data(tracee, addr, &lines, sizeof lines);
		return status < 0 ? status : 1;
	case TIOCMBIS:
	case TIOCMBIC:
	case TIOCMSET:
		break;
	default:
		return 0;
	}

	status = read_data(tracee, &value, addr, sizeof value);
	if (status < 0)
		return status;
	if (request == TIOCMBIS)
		lines |= value;
	else if (request == TIOCMBIC)
		lines &= ~value;
	else
		lines = value;
	notify('L', (lines & TIOCM_DTR ? 1 : 0) | (lines & TIOCM_RTS ? 2 : 0));
	return 1;
}

int fake_serial_callback(Extension *extension, ExtensionEvent event,
			 intptr_t data1, intptr_t data2)
{
	static FilteredSysnum filtered[] = {
		{ PR_ioctl, FILTER_SYSEXIT },
		{ PR_flock, FILTER_SYSEXIT },
		FILTERED_SYSNUM_END,
	};
	Tracee *tracee;
	bool *voided;
	int status;

	(void) data2;

	switch (event) {
	case INITIALIZATION:
		extension->filtered_sysnums = filtered;
		return 0;
	case INHERIT_PARENT:
		return 1;	/* children get their own flag */
	case SYSCALL_ENTER_END:
	case SYSCALL_EXIT_END:
		break;
	default:
		return 0;
	}

	tracee = TRACEE(extension);
	if (!extension->config)
		extension->config = talloc_zero(extension, bool);
	voided = (bool *) extension->config;
	if (!voided)
		return -ENOMEM;

	if (event == SYSCALL_ENTER_END) {
		*voided = false;
		if ((int) data1 < 0)
			return 0;
		status = emulate(tracee);
		if (status <= 0)
			return status;
		set_sysnum(tracee, PR_void);
		*voided = true;
	}
	else if (*voided) {
		poke_reg(tracee, SYSARG_RESULT, 0);
		*voided = false;
	}
	return 0;
}
