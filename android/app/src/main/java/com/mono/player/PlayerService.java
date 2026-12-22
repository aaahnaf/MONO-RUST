package com.mono.player;

import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.app.Service;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.content.pm.ServiceInfo;
import android.graphics.drawable.Icon;
import android.media.AudioAttributes;
import android.media.AudioFocusRequest;
import android.media.AudioManager;
import android.media.MediaMetadata;
import android.media.session.MediaSession;
import android.media.session.PlaybackState;
import android.os.Build;
import android.os.Handler;
import android.os.IBinder;
import android.os.Looper;

/** Keeps playback alive in the background and shows lock screen / notification controls. */
public class PlayerService extends Service {

    static volatile PlayerService instance;

    static {
        try {
            System.loadLibrary("mono");
        } catch (Throwable ignored) {
        }
    }

    /** Implemented in Rust. 1 play, 2 pause, 3 next, 4 previous, 5 seek (ms), 6 toggle. */
    static native void nativeCommand(int code, long arg);

    private static final String CHANNEL = "mono";
    private final Handler main = new Handler(Looper.getMainLooper());
    private MediaSession session;
    private NotificationManager nm;
    private String title = "Mono";
    private String artist = "";
    private boolean playing;
    private boolean foreground;
    private long pos;
    private long dur;
    private AudioManager audio;
    private AudioFocusRequest focus;
    private boolean hasFocus;
    private boolean resumeOnFocus;

    /** Headphones unplugged: pause instead of playing out loud. */
    private final BroadcastReceiver noisy = new BroadcastReceiver() {
        @Override
        public void onReceive(Context c, Intent i) {
            cmd(2, 0);
        }
    };

    private static void cmd(int code, long arg) {
        try {
            nativeCommand(code, arg);
        } catch (Throwable ignored) {
        }
    }

    public static void update(final String t, final String a, final boolean p, final long pos, final long dur) {
        final PlayerService s = instance;
        if (s == null) return;
        s.main.post(new Runnable() {
            @Override
            public void run() {
                s.apply(t, a, p, pos, dur);
            }
        });
    }

    @Override
    public IBinder onBind(Intent intent) {
        return null;
    }

    @Override
    public void onCreate() {
        super.onCreate();
        instance = this;
        nm = (NotificationManager) getSystemService(NOTIFICATION_SERVICE);
        if (Build.VERSION.SDK_INT >= 26) {
            nm.createNotificationChannel(new NotificationChannel(CHANNEL, "Playback", NotificationManager.IMPORTANCE_LOW));
        }
        session = new MediaSession(this, "Mono");
        session.setCallback(new MediaSession.Callback() {
            @Override public void onPlay() { cmd(1, 0); }
            @Override public void onPause() { cmd(2, 0); }
            @Override public void onStop() { cmd(2, 0); }
            @Override public void onSkipToNext() { cmd(3, 0); }
            @Override public void onSkipToPrevious() { cmd(4, 0); }
            @Override public void onSeekTo(long p) { cmd(5, p); }
        });
        session.setActive(true);
        audio = (AudioManager) getSystemService(AUDIO_SERVICE);
        focus = new AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN)
                .setAudioAttributes(new AudioAttributes.Builder()
                        .setUsage(AudioAttributes.USAGE_MEDIA)
                        .setContentType(AudioAttributes.CONTENT_TYPE_MUSIC)
                        .build())
                .setOnAudioFocusChangeListener(new AudioManager.OnAudioFocusChangeListener() {
                    @Override
                    public void onAudioFocusChange(int change) {
                        if (change == AudioManager.AUDIOFOCUS_LOSS) {
                            hasFocus = false;
                            resumeOnFocus = false;
                            cmd(2, 0);
                        } else if (change == AudioManager.AUDIOFOCUS_LOSS_TRANSIENT) {
                            // A call or voice message: pause now, resume afterwards.
                            resumeOnFocus = playing;
                            cmd(2, 0);
                        } else if (change == AudioManager.AUDIOFOCUS_GAIN && resumeOnFocus) {
                            resumeOnFocus = false;
                            cmd(1, 0);
                        }
                    }
                })
                .build();
        registerReceiver(noisy, new IntentFilter(AudioManager.ACTION_AUDIO_BECOMING_NOISY));
        enterForeground();
    }

    @Override
    public int onStartCommand(Intent i, int flags, int startId) {
        if (i != null && i.getAction() != null) {
            String a = i.getAction();
            if (a.equals("prev")) {
                cmd(4, 0);
            } else if (a.equals("next")) {
                cmd(3, 0);
            } else if (a.equals("toggle")) {
                cmd(6, 0);
            } else if (a.equals("update")) {
                apply(i.getStringExtra("t"), i.getStringExtra("a"), i.getBooleanExtra("p", false),
                        i.getLongExtra("pos", 0), i.getLongExtra("dur", 0));
            }
        }
        return START_NOT_STICKY;
    }

    @Override
    public void onDestroy() {
        instance = null;
        unregisterReceiver(noisy);
        audio.abandonAudioFocusRequest(focus);
        if (session != null) session.release();
        super.onDestroy();
    }

    private void apply(String t, String a, boolean p, long position, long duration) {
        title = t == null ? "Mono" : t;
        artist = a == null ? "" : a;
        playing = p;
        pos = position;
        dur = duration;
        if (playing && !hasFocus) {
            hasFocus = audio.requestAudioFocus(focus) == AudioManager.AUDIOFOCUS_REQUEST_GRANTED;
        }
        session.setMetadata(new MediaMetadata.Builder()
                .putString(MediaMetadata.METADATA_KEY_TITLE, title)
                .putString(MediaMetadata.METADATA_KEY_ARTIST, artist)
                .putLong(MediaMetadata.METADATA_KEY_DURATION, dur)
                .build());
        session.setPlaybackState(new PlaybackState.Builder()
                .setActions(PlaybackState.ACTION_PLAY | PlaybackState.ACTION_PAUSE | PlaybackState.ACTION_PLAY_PAUSE
                        | PlaybackState.ACTION_SKIP_TO_NEXT | PlaybackState.ACTION_SKIP_TO_PREVIOUS
                        | PlaybackState.ACTION_SEEK_TO)
                .setState(playing ? PlaybackState.STATE_PLAYING : PlaybackState.STATE_PAUSED, pos, playing ? 1f : 0f)
                .build());
        if (playing && !foreground) {
            enterForeground();
        } else if (!playing && foreground) {
            // Paused: the notification stays, but the system may now reclaim the process.
            stopForeground(false);
            foreground = false;
        }
        nm.notify(1, build());
    }

    private void enterForeground() {
        try {
            if (Build.VERSION.SDK_INT >= 29) {
                startForeground(1, build(), ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PLAYBACK);
            } else {
                startForeground(1, build());
            }
            foreground = true;
        } catch (Throwable ignored) {
        }
    }

    private PendingIntent action(String name) {
        return PendingIntent.getService(this, name.hashCode(), new Intent(this, PlayerService.class).setAction(name),
                PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT);
    }

    private Notification build() {
        Notification.Builder b = Build.VERSION.SDK_INT >= 26 ? new Notification.Builder(this, CHANNEL) : new Notification.Builder(this);
        PendingIntent open = PendingIntent.getActivity(this, 0,
                new Intent(this, MainActivity.class).addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP | Intent.FLAG_ACTIVITY_NEW_TASK),
                PendingIntent.FLAG_IMMUTABLE);
        b.setSmallIcon(android.R.drawable.ic_media_play)
                .setContentTitle(title)
                .setContentText(artist)
                .setContentIntent(open)
                .setOnlyAlertOnce(true)
                .setShowWhen(false)
                .setVisibility(Notification.VISIBILITY_PUBLIC)
                .addAction(new Notification.Action.Builder(Icon.createWithResource(this, android.R.drawable.ic_media_previous), "Previous", action("prev")).build())
                .addAction(new Notification.Action.Builder(
                        Icon.createWithResource(this, playing ? android.R.drawable.ic_media_pause : android.R.drawable.ic_media_play),
                        playing ? "Pause" : "Play", action("toggle")).build())
                .addAction(new Notification.Action.Builder(Icon.createWithResource(this, android.R.drawable.ic_media_next), "Next", action("next")).build())
                .setStyle(new Notification.MediaStyle()
                        .setMediaSession(session.getSessionToken())
                        .setShowActionsInCompactView(0, 1, 2));
        return b.build();
    }
}
