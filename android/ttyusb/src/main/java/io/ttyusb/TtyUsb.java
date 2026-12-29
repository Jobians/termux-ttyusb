package io.ttyusb;

import android.content.Context;
import android.hardware.usb.UsbDevice;
import android.hardware.usb.UsbDeviceConnection;
import android.hardware.usb.UsbManager;
import android.os.ParcelFileDescriptor;
import java.io.File;
import java.io.IOException;

/**
 * One open adapter, seen as /dev/ttyUSB0 by the commands run through it.
 * The app needs USB permission first, and useLegacyPackaging for jniLibs.
 */
public final class TtyUsb implements AutoCloseable {
    static {
        System.loadLibrary("ttyusb_jni");
    }

    private final Context context;
    private final UsbDeviceConnection connection;
    private final File socket;
    private final String port;
    private long handle;

    public TtyUsb(Context context, UsbDevice device) throws IOException {
        this.context = context.getApplicationContext();
        UsbManager manager = (UsbManager) context.getSystemService(Context.USB_SERVICE);
        connection = manager.openDevice(device);
        if (connection == null) {
            throw new IOException("cannot open the USB device");
        }
        socket = new File(context.getCacheDir(), "tty.sock");
        socket.delete();
        try {
            // The bridge gets its own copy of the descriptor, and closes it
            int fd = ParcelFileDescriptor.fromFd(connection.getFileDescriptor()).detachFd();
            handle = nativeStart(fd, socket.getPath());
        } catch (IOException | RuntimeException e) {
            connection.close();
            throw e;
        }
        port = nativePort(handle);
    }

    /** A command that runs under PRoot with the adapter at /dev/ttyUSB0 */
    public ProcessBuilder command(String... args) {
        String libs = context.getApplicationInfo().nativeLibraryDir;
        String[] full = new String[args.length + 3];
        full[0] = libs + "/libproot.so";
        full[1] = "-b";
        full[2] = port + ":/dev/ttyUSB0";
        System.arraycopy(args, 0, full, 3, args.length);
        ProcessBuilder builder = new ProcessBuilder(full);
        builder.environment().put("FAKE_TTY", port);
        builder.environment().put("TTYUSB_SOCKET", socket.getPath());
        builder.environment().put("PROOT_LOADER", libs + "/libproot-loader.so");
        builder.environment().put("PROOT_TMP_DIR", context.getCacheDir().getPath());
        return builder;
    }

    /** Stop your commands first. Throws if the bridge had failed. */
    @Override
    public synchronized void close() throws IOException {
        if (handle == 0) {
            return;
        }
        long old = handle;
        handle = 0;
        try {
            nativeStop(old);
        } finally {
            connection.close();
        }
    }

    private static native long nativeStart(int fd, String socket) throws IOException;
    private static native String nativePort(long handle);
    private static native void nativeStop(long handle) throws IOException;
}
