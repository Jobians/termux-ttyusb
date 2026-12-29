package io.ttyusb.sample;

import android.app.Activity;
import android.app.PendingIntent;
import android.content.Intent;
import android.hardware.usb.UsbDevice;
import android.hardware.usb.UsbManager;
import android.os.Build;
import android.os.Bundle;
import android.widget.Button;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.TextView;
import io.ttyusb.TtyUsb;
import java.io.InputStream;

/** Reads the first USB serial board for 10 seconds */
public class MainActivity extends Activity {
    private TextView view;
    private Button button;

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        LinearLayout layout = new LinearLayout(this);
        layout.setOrientation(LinearLayout.VERTICAL);
        layout.setPadding(32, 160, 32, 96);
        button = new Button(this);
        button.setText("Read board");
        button.setOnClickListener(v -> read());
        view = new TextView(this);
        view.setTextIsSelectable(true);
        ScrollView scroll = new ScrollView(this);
        scroll.addView(view);
        layout.addView(button);
        layout.addView(scroll);
        setContentView(layout);
    }

    private void show(String text) {
        runOnUiThread(() -> view.append(text));
    }

    private void read() {
        view.setText("");
        UsbManager manager = (UsbManager) getSystemService(USB_SERVICE);
        UsbDevice device = manager.getDeviceList().values().stream().findFirst().orElse(null);
        if (device == null) {
            show("No USB device found\n");
            return;
        }
        if (!manager.hasPermission(device)) {
            int flags = Build.VERSION.SDK_INT >= 31 ? PendingIntent.FLAG_MUTABLE : 0;
            Intent intent = new Intent("io.ttyusb.sample.USB").setPackage(getPackageName());
            manager.requestPermission(device, PendingIntent.getBroadcast(this, 0, intent, flags));
            show("Allow USB access, then tap Read board again\n");
            return;
        }
        button.setEnabled(false);
        new Thread(() -> {
            try (TtyUsb tty = new TtyUsb(this, device)) {
                Process process = tty.command("/system/bin/toybox", "timeout", "10",
                        "/system/bin/toybox", "cat", "/dev/ttyUSB0")
                        .redirectErrorStream(true).start();
                InputStream in = process.getInputStream();
                byte[] data = new byte[1024];
                for (int n = in.read(data); n >= 0; n = in.read(data)) {
                    show(new String(data, 0, n));
                }
                show("\nexit " + process.waitFor() + "\n");
            } catch (Exception | UnsatisfiedLinkError e) {
                show("\n" + e + "\n");
            }
            runOnUiThread(() -> button.setEnabled(true));
        }).start();
    }
}
