package io.ttyusb.sample;

import android.app.Activity;
import android.app.PendingIntent;
import android.content.Intent;
import android.hardware.usb.UsbDevice;
import android.hardware.usb.UsbManager;
import android.os.Build;
import android.os.Bundle;
import android.graphics.Color;
import android.graphics.Typeface;
import android.widget.*;

import io.ttyusb.TtyUsb;
import java.io.InputStream;

public class MainActivity extends Activity {
    private TextView output, status;
    private Button button;

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);

        LinearLayout layout = new LinearLayout(this);
        layout.setOrientation(LinearLayout.VERTICAL);
        layout.setPadding(24, 40, 24, 24);
        layout.setBackgroundColor(Color.rgb(245, 247, 250));

        TextView title = new TextView(this);
        title.setText("USB Serial Monitor");
        title.setTextSize(22);
        title.setTextColor(Color.BLACK);
        title.setTypeface(null, Typeface.BOLD);

        status = new TextView(this);
        status.setText("● Disconnected");
        status.setTextColor(Color.RED);
        status.setPadding(0, 20, 0, 20);

        button = new Button(this);
        button.setText("Read Board");

        Button clear = new Button(this);
        clear.setText("Clear Output");

        output = new TextView(this);
        output.setTextSize(13);
        output.setTextColor(Color.rgb(0, 180, 80));
        output.setTypeface(Typeface.MONOSPACE);
        output.setTextIsSelectable(true);
        output.setPadding(12, 12, 12, 12);
        output.setBackgroundColor(Color.rgb(25, 30, 35));

        ScrollView scroll = new ScrollView(this);
        scroll.addView(output);

        layout.addView(title);
        layout.addView(status);
        layout.addView(button);
        layout.addView(clear);
        layout.addView(scroll,
                new LinearLayout.LayoutParams(-1, 0, 1));

        setContentView(layout);

        button.setOnClickListener(v -> read());

        clear.setOnClickListener(v -> output.setText(""));
    }

    private void show(String text) {
        runOnUiThread(() -> output.append(text));
    }

    private void read() {
        output.setText("");

        UsbManager manager = (UsbManager)
                getSystemService(USB_SERVICE);

        UsbDevice device = manager.getDeviceList()
                .values().stream().findFirst().orElse(null);

        if (device == null) {
            show("No USB device found\n");
            return;
        }

        if (!manager.hasPermission(device)) {
            int flags = Build.VERSION.SDK_INT >= 31
                    ? PendingIntent.FLAG_MUTABLE : 0;

            Intent intent = new Intent(
                    "io.ttyusb.sample.USB")
                    .setPackage(getPackageName());

            manager.requestPermission(device,
                    PendingIntent.getBroadcast(
                            this, 0, intent, flags));

            show("Allow USB access, then tap Read Board again\n");
            return;
        }

        button.setEnabled(false);
        status.setText("● Connected");
        status.setTextColor(Color.rgb(0, 160, 70));

        new Thread(() -> {
            try (TtyUsb tty = new TtyUsb(this, device)) {

                Process process = tty.command(
                        "/system/bin/toybox",
                        "timeout", "10",
                        "/system/bin/toybox",
                        "cat", "/dev/ttyUSB0")
                        .redirectErrorStream(true).start();

                try (InputStream in = process.getInputStream()) {
                    byte[] data = new byte[1024];

                    for (int n = in.read(data);
                         n >= 0;
                         n = in.read(data)) {
                        show(new String(data, 0, n));
                    }
                }

                show("\nexit " + process.waitFor() + "\n");

            } catch (Exception | UnsatisfiedLinkError e) {
                show("\n" + e + "\n");
            }

            runOnUiThread(() -> {
                button.setEnabled(true);
                status.setText("● Disconnected");
                status.setTextColor(Color.RED);
            });

        }).start();
    }
}