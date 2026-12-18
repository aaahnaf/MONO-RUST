package com.mono.player;

import android.app.NativeActivity;
import android.content.Intent;
import android.os.Build;

/** Hosts the Rust UI. Back sends the app to the background so music keeps playing. */
public class MainActivity extends NativeActivity {

    @Override
    public void onBackPressed() {
        moveTaskToBack(true);
    }

    /** Called from Rust whenever the song or play state changes. */
    public void mediaUpdate(String title, String artist, boolean playing, long posMs, long durMs) {
        if (PlayerService.instance != null) {
            PlayerService.update(title, artist, playing, posMs, durMs);
            return;
        }
        Intent i = new Intent(this, PlayerService.class)
                .setAction("update")
                .putExtra("t", title)
                .putExtra("a", artist)
                .putExtra("p", playing)
                .putExtra("pos", posMs)
                .putExtra("dur", durMs);
        try {
            if (Build.VERSION.SDK_INT >= 26) {
                startForegroundService(i);
            } else {
                startService(i);
            }
        } catch (Throwable ignored) {
        }
    }
}
