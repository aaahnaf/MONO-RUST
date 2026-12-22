package com.mono.player;

import android.app.Activity;
import android.content.Intent;
import android.graphics.Color;
import android.os.Build;
import android.os.Bundle;
import android.util.Log;
import android.view.View;
import android.widget.Button;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.TextView;

import java.io.File;
import java.nio.file.Files;

/**
 * Starts the Rust app. If the last run failed, or the native library cannot be
 * loaded, it shows the reason on screen instead of silently closing.
 */
public class LauncherActivity extends Activity {

    private boolean started;

    private File crashFile() {
        return new File(getFilesDir(), "crash.txt");
    }

    private String read(File f) {
        try {
            return new String(Files.readAllBytes(f.toPath()));
        } catch (Throwable t) {
            return "Unreadable crash file";
        }
    }

    @Override
    protected void onCreate(Bundle b) {
        super.onCreate(b);
        final Thread.UncaughtExceptionHandler prev = Thread.getDefaultUncaughtExceptionHandler();
        Thread.setDefaultUncaughtExceptionHandler(new Thread.UncaughtExceptionHandler() {
            @Override
            public void uncaughtException(Thread t, Throwable e) {
                try {
                    Files.write(crashFile().toPath(), ("Java crash in " + t.getName() + "\n" + Log.getStackTraceString(e)).getBytes());
                } catch (Throwable ignored) {
                }
                if (prev != null) prev.uncaughtException(t, e);
            }
        });
    }

    @Override
    protected void onResume() {
        super.onResume();
        String err = null;
        File f = crashFile();
        if (f.exists()) {
            err = read(f);
        }
        if (err == null && !started) {
            try {
                System.loadLibrary("mono");
            } catch (Throwable t) {
                err = "Could not load libmono.so\n" + Log.getStackTraceString(t);
            }
        }
        if (err != null) {
            showError(err);
            return;
        }
        if (started) {
            finish();
            return;
        }
        started = true;
        startActivity(new Intent(this, MainActivity.class));
    }

    private void showError(String err) {
        LinearLayout box = new LinearLayout(this);
        box.setOrientation(LinearLayout.VERTICAL);
        box.setBackgroundColor(Color.BLACK);
        box.setPadding(48, 120, 48, 48);

        TextView head = new TextView(this);
        head.setText("Mono could not start");
        head.setTextColor(Color.WHITE);
        head.setTextSize(22);
        box.addView(head);

        TextView info = new TextView(this);
        info.setText(Build.MANUFACTURER + " " + Build.MODEL + ", Android " + Build.VERSION.RELEASE + ", " + Build.SUPPORTED_ABIS[0]);
        info.setTextColor(0xFF888888);
        info.setTextSize(12);
        info.setPadding(0, 16, 0, 0);
        box.addView(info);

        TextView body = new TextView(this);
        body.setText(err);
        body.setTextColor(0xFFCCCCCC);
        body.setTextSize(12);
        body.setTextIsSelectable(true);
        body.setPadding(0, 32, 0, 32);
        box.addView(body);

        Button retry = new Button(this);
        retry.setText("Try again");
        retry.setOnClickListener(new View.OnClickListener() {
            @Override
            public void onClick(View v) {
                crashFile().delete();
                recreate();
            }
        });
        box.addView(retry);

        ScrollView sv = new ScrollView(this);
        sv.setBackgroundColor(Color.BLACK);
        sv.addView(box);
        setContentView(sv);
    }
}
