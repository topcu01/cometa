package io.github.topcu01.cometa;

import android.Manifest;
import android.app.Activity;
import android.content.Intent;
import android.content.pm.ApplicationInfo;
import android.content.pm.PackageManager;
import android.graphics.Color;
import android.graphics.drawable.GradientDrawable;
import android.os.Build;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.util.TypedValue;
import android.view.Gravity;
import android.view.MotionEvent;
import android.view.View;
import android.view.WindowInsets;
import android.view.WindowInsetsController;
import android.view.WindowManager;
import android.widget.Button;
import android.widget.FrameLayout;
import android.widget.LinearLayout;
import android.widget.TextView;

import org.json.JSONObject;

import java.util.Locale;

/** One screen: the video, two sticks, Safe mode, and a large button to land. */
public final class MainActivity extends Activity implements Drone.Listener {
    private static final int GREEN = 0xFF1E7D45, RED = 0xFFC62828, DARK_RED = 0xFF6B2326, GREY = 0xFF3A4048, AMBER = 0xFFB26A00;
    /** Refresh of the sticks. The core centres them when it stops for 250 ms. */
    private static final int STICKS_MS = 30;
    private static final int HOLD_MS = 1500;

    private final Handler main = new Handler(Looper.getMainLooper());
    private Stick left, right;
    private TextView readings, way, message;
    private Button safe, land, takeoff, connect, forget, leave, ask;
    private View start;
    private Drone drone;
    private boolean flying, front, safeOn = true, motors, ended, cut, homeKnown, returning, heldInAir;
    private long wifiLostAt, takeoffAt, noticeUntil;
    private String notice = "";
    private String ip;
    private int port;
    private int ticks;

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        getWindow().addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
        Core.home(getFilesDir().getPath());
        Thread.UncaughtExceptionHandler system = Thread.getDefaultUncaughtExceptionHandler();
        if (!(system instanceof LastWord)) {
            Thread.setDefaultUncaughtExceptionHandler(new LastWord(system));
        }
        build();
        main.post(tick);
        String ip = getIntent().getStringExtra("ip");
        boolean debug = (getApplicationInfo().flags & ApplicationInfo.FLAG_DEBUGGABLE) != 0;
        if (debug && ip != null) fly(ip, getIntent().getIntExtra("port", 9003)); // simulated drone
        int weakBars = getIntent().getIntExtra("weakBars", -1);
        if (debug && weakBars >= 0) {
            getSystemService(android.net.ConnectivityManager.class).registerNetworkCallback(
                    new android.net.NetworkRequest.Builder()
                            .addTransportType(android.net.NetworkCapabilities.TRANSPORT_WIFI).build(),
                    new android.net.ConnectivityManager.NetworkCallback() {
                        @Override
                        public void onCapabilitiesChanged(android.net.Network n, android.net.NetworkCapabilities now) {
                            Drone.signal(MainActivity.this, now, weakBars);
                        }
                    });
        }
    }

    /** If the app breaks, the last thing the drone hears is not a stick held to one side. */
    private static final class LastWord implements Thread.UncaughtExceptionHandler {
        private final Thread.UncaughtExceptionHandler system;

        LastWord(Thread.UncaughtExceptionHandler system) {
            this.system = system;
        }

        @Override
        public void uncaughtException(Thread thread, Throwable e) {
            try {
                Core.sticks(0, 0, 0, 0, false);
                Thread.sleep(200); // four samples
            } catch (Throwable ignored) {
                // Nothing may keep the system from closing the app.
            }
            system.uncaughtException(thread, e);
        }
    }

    private void build() {
        FrameLayout root = new FrameLayout(this);
        root.setBackgroundColor(Color.BLACK);
        root.addView(new Screen(this), at(-1, -1, Gravity.CENTER, 0));

        left = new Stick(this, "yüksel / alçal", "sola / sağa dön");
        right = new Stick(this, "ileri / geri", "sola / sağa git");
        root.addView(left, at(dp(230), dp(230), Gravity.BOTTOM | Gravity.START, 12));
        root.addView(right, at(dp(230), dp(230), Gravity.BOTTOM | Gravity.END, 12));

        LinearLayout top = new LinearLayout(this);
        top.setOrientation(LinearLayout.VERTICAL);
        top.setBackgroundColor(0x99000000);
        top.setPadding(dp(16), dp(6), dp(16), dp(6));
        readings = label(20);
        way = label(14);
        message = label(16);
        message.setAccessibilityLiveRegion(View.ACCESSIBILITY_LIVE_REGION_POLITE);
        top.addView(readings);
        top.addView(way);
        top.addView(message);
        root.addView(top, at(-1, -2, Gravity.TOP, 0));

        LinearLayout middle = new LinearLayout(this);
        middle.setOrientation(LinearLayout.VERTICAL);
        safe = button("", 16, GREEN, v -> toggleSafe());
        takeoff = button("KALK (basılı tut)", 16, GREY, null);
        takeoff.setOnTouchListener(this::holdTakeoff);
        land = button("İNİŞ YAP", 28, RED, v -> Core.land());
        middle.addView(safe, row(48));
        middle.addView(takeoff, row(48));
        middle.addView(land, row(84));
        root.addView(middle, at(dp(250), -2, Gravity.BOTTOM | Gravity.CENTER_HORIZONTAL, 14));

        leave = button("Bağlantıyı kes", 14, GREY, v -> leave());
        root.addView(leave, at(-2, dp(48), Gravity.TOP | Gravity.END, 8));

        ask = button("Bağlantı kopunca ne yapar? (yalnız sorar)", 14, GREY, v -> Core.askSignalLost());
        FrameLayout.LayoutParams below = at(-2, dp(48), Gravity.TOP | Gravity.END, 8);
        below.topMargin = dp(96);
        root.addView(ask, below);

        LinearLayout panel = new LinearLayout(this);
        panel.setOrientation(LinearLayout.VERTICAL);
        panel.setGravity(Gravity.CENTER);
        panel.setBackgroundColor(0xFF14181D);
        TextView title = label(26);
        title.setText("Neo'ya bağlan");
        title.setGravity(Gravity.CENTER);
        TextView note = label(16);
        note.setGravity(Gravity.CENTER);
        note.setText("Neo açık ve yakınında olsun. DJI Fly kapalı olsun.\nHer bağlantı Güvenli kipte başlar: görüntü gelir, çubuklar çalışmaz.");
        connect = button("BAĞLAN", 22, GREEN, v -> connect());
        forget = button("Başka bir Neo eşleştir", 14, GREY, v -> {
            Drone.forget(this);
            connect();
        });
        panel.addView(title, row(-2));
        panel.addView(note, row(-2));
        panel.addView(connect, row(72));
        Button rules = button("Eve dönüş ayarları", 14, GREY, v -> new HomeRules(this).ask());
        panel.addView(forget, row(48));
        panel.addView(rules, row(48));
        for (View v : new View[] {connect, forget, rules}) {
            ((LinearLayout.LayoutParams) v.getLayoutParams()).width = dp(320);
        }
        start = panel;
        root.addView(panel, at(-1, -1, Gravity.CENTER, 0));
        top.bringToFront();
        setContentView(root);
        root.setOnApplyWindowInsetsListener((v, insets) -> {
            android.graphics.Insets cut = insets.getInsets(WindowInsets.Type.displayCutout());
            v.setPadding(cut.left, 0, cut.right, 0);
            return insets;
        });
        showStart(true);
    }

    private void connect() {
        String[] needed = Build.VERSION.SDK_INT >= 33
                ? new String[] {Manifest.permission.BLUETOOTH_SCAN, Manifest.permission.BLUETOOTH_CONNECT,
                    Manifest.permission.POST_NOTIFICATIONS}
                : new String[] {Manifest.permission.BLUETOOTH_SCAN, Manifest.permission.BLUETOOTH_CONNECT};
        if (checkSelfPermission(Manifest.permission.BLUETOOTH_CONNECT) != PackageManager.PERMISSION_GRANTED
                || checkSelfPermission(Manifest.permission.BLUETOOTH_SCAN) != PackageManager.PERMISSION_GRANTED) {
            requestPermissions(needed, 1);
            return;
        }
        if (drone != null) drone.close();
        drone = new Drone(this, this);
        connect.setEnabled(false);
        forget.setEnabled(false);
        drone.connect();
    }

    @Override
    public void onRequestPermissionsResult(int code, String[] names, int[] results) {
        if (checkSelfPermission(Manifest.permission.BLUETOOTH_CONNECT) == PackageManager.PERMISSION_GRANTED
                && checkSelfPermission(Manifest.permission.BLUETOOTH_SCAN) == PackageManager.PERMISSION_GRANTED) {
            connect();
        } else {
            message.setText("Neo'yu bulmak için \"Yakındaki cihazlar\" izni gerekli.");
        }
    }

    @Override
    public void stage(String text) {
        message.setText(text);
    }

    @Override
    public void joined() {
        wifiLostAt = 0;
        // After a loss the core asks for its place again by itself, on the new network.
        if (!flying) fly("192.168.2.1", 9003);
    }

    @Override
    public void lost() {
        wifiLostAt = System.currentTimeMillis();
    }

    @Override
    public void failed(String why) {
        message.setText(why);
        connect.setEnabled(true);
        forget.setEnabled(true);
    }

    private void fly(String ip, int port) {
        this.ip = ip;
        this.port = port;
        // Readable over USB, by no other app. Metres only, never a position.
        java.io.File flights = getExternalFilesDir("ucuslar");
        Core.start(ip, port, flights == null ? "" : flights.getPath());
        new HomeRules(this).tell();
        Core.away(!front);
        flying = true;
        ended = false;
        safeOn = true;
        startForegroundService(new Intent(this, FlightService.class));
        showStart(false);
    }

    private void leave() {
        if (cut && ended) {
            // In the air nobody can press the button of the Neo to pair: the phone is still
            // on its Wi-Fi, and a new session needs no more.
            fly(ip, port);
            return;
        }
        if (motors) {
            message.setText("Motorlar dönüyor: önce İNİŞ YAP'a basın");
            return;
        }
        end();
        showStart(true);
        message.setText("");
    }

    private void end() {
        flying = false;
        cut = false;
        if (drone != null) drone.close();
        drone = null;
        Core.stop();
        stopService(new Intent(this, FlightService.class));
    }

    private void showStart(boolean on) {
        start.setVisibility(on ? View.VISIBLE : View.GONE);
        leave.setVisibility(on ? View.GONE : View.VISIBLE);
        ask.setVisibility(View.GONE);
        readings.setVisibility(on ? View.GONE : View.VISIBLE);
        way.setVisibility(on ? View.GONE : View.VISIBLE);
        connect.setEnabled(true);
        forget.setEnabled(true);
        forget.setVisibility(Drone.known(this) ? View.VISIBLE : View.GONE);
    }

    private void toggleSafe() {
        // In the air Safe mode takes the sticks away from the pilot: land first.
        if (!safeOn && motors) {
            message.setText("Havada Güvenli kip açılmaz: önce İNİŞ YAP'a basın");
            return;
        }
        Core.safe(!safeOn);
    }

    /** What the pilot has just asked for and cannot be. */
    private void notice(String text) {
        notice = text;
        noticeUntil = System.currentTimeMillis() + 5000;
    }

    /** One button, one place: take off on the ground, home in the air, and stop on the way there. */
    private void held() {
        if (!heldInAir) {
            if (!safeOn) Core.takeoff();
        } else if (safeOn) {
            notice("Eve dönemez: Güvenli kip açık. Önce kapatın.");
        } else if (!homeKnown) {
            notice("Eve dönemez: Neo kalkış noktasını kaydetmedi (GPS yok). Siz getirin ya da İNİŞ YAP'a basın.");
        } else {
            Core.goHome();
        }
    }

    private boolean holdTakeoff(View v, MotionEvent e) {
        switch (e.getActionMasked()) {
            case MotionEvent.ACTION_DOWN:
                if (returning) {
                    Core.stopHome();
                    break;
                }
                heldInAir = motors;
                takeoffAt = System.currentTimeMillis();
                v.setPressed(true);
                break;
            case MotionEvent.ACTION_UP:
            case MotionEvent.ACTION_CANCEL:
                takeoffAt = 0;
                v.setPressed(false);
                break;
            default:
                break;
        }
        return true;
    }

    private final Runnable tick = new Runnable() {
        @Override
        public void run() {
            main.postDelayed(this, STICKS_MS);
            if (!flying) return;
            if (front) {
                Core.sticks(left.x, left.y, right.x, right.y, left.held || right.held);
                // It means what the button said when the finger came down, or nothing.
                if (heldInAir != motors) takeoffAt = 0;
                if (takeoffAt != 0 && System.currentTimeMillis() - takeoffAt >= HOLD_MS) {
                    takeoffAt = 0;
                    held();
                }
            }
            if (++ticks % 5 == 0) show(Core.state());
        }
    };

    private void show(String json) {
        try {
            JSONObject s = new JSONObject(json);
            safeOn = s.getBoolean("safe");
            motors = s.getBoolean("motors");
            ended = s.getString("stage").equals("error");
            // Cut off in the air: so it stays until a new session hears the Neo.
            cut = ended ? cut || motors : cut && s.isNull("height");
            boolean ready = s.getBoolean("ready");
            int battery = s.isNull("battery") ? -1 : s.getInt("battery");
            readings.setText(String.format(new Locale("tr"), "Pil %s   Yükseklik %s   Uzaklık %s   Uydu %s",
                    battery < 0 ? "—" : "%" + battery, metres(s, "height"), metres(s, "distance"),
                    s.isNull("sats") ? "—" : s.getString("sats")));
            readings.setTextColor(battery >= 0 && battery <= 20 ? 0xFFFF8A80 : Color.WHITE);

            safe.setText(safeOn ? "GÜVENLİ KİP AÇIK" : "ÇUBUKLAR ÇALIŞIYOR");
            safe.setBackground(shape(safeOn ? GREEN : AMBER));
            for (View v : new View[] {left, right, takeoff}) {
                v.setEnabled(!safeOn || v == takeoff && motors);
                v.setAlpha(safeOn ? 0.45f : 1);
            }
            homeKnown = s.getBoolean("home");
            boolean going = s.getBoolean("going_home"), counting = !s.isNull("home_countdown");
            returning = motors && (going || counting);
            takeoff.setText(returning ? "DÖNÜŞÜ DURDUR" : motors ? "EVE DÖN (basılı tut)" : "KALK (basılı tut)");
            takeoff.setBackground(shape(returning ? AMBER : GREY));
            way.setText(s.isNull("turn_at") ? (motors ? "Eve dönüş hesaplanamıyor (GPS ya da pil verisi yok)" : "")
                    : String.format(new Locale("tr"), "Eve dönüşe yeter: %.0f m / %d dk %02d sn · Pil %%%d olunca döner",
                            s.getDouble("reach"), (int) s.getDouble("turn_in") / 60,
                            (int) s.getDouble("turn_in") % 60, (int) Math.ceil(s.getDouble("turn_at"))));
            ask.setVisibility(safeOn && !motors && s.isNull("signal_lost") ? View.VISIBLE : View.GONE);
            if (!motors && !s.isNull("signal_lost")) way.setText(signalLost(s.getString("signal_lost")));
            String warning = s.isNull("home_warning") ? "" : s.getString("home_warning");
            land.setBackground(shape(motors ? RED : DARK_RED));
            leave.setText(ended && cut ? "YENİDEN BAĞLAN" : "Bağlantıyı kes");
            leave.setBackground(shape(ended && cut ? AMBER : GREY));

            double silence = s.isNull("silence") ? 0 : s.getDouble("silence");
            String text;
            if (ended) {
                // The session is over: the last height and battery are old, and only a new one helps.
                text = cut ? "BAĞLANTI BİTTİ, komut gitmiyor. Neo'ya yaklaşın, YENİDEN BAĞLAN'a basın."
                        : Messages.turkish(s.getString("error"));
            } else if (wifiLostAt != 0 || silence > 2) {
                text = String.format(new Locale("tr"),
                        "BAĞLANTI KOPTU (%.0f sn). Komut gitmiyor. Neo'ya yaklaşın; kendisi yeniden bağlanır.",
                        silence);
            } else if (s.getBoolean("landing")) {
                text = "İNİYOR. İptal için sol çubuğu yukarı itin.";
            } else if (counting) {
                text = String.format(new Locale("tr"),
                        "PİL AZALDI: %.0f sn sonra eve dönüyor. İstemiyorsanız DÖNÜŞÜ DURDUR.",
                        s.getDouble("home_countdown"));
            } else if (going) {
                boolean climbs = !s.isNull("distance") && s.getDouble("distance") > 20;
                text = "EVE DÖNÜYOR" + (climbs ? ", önce yükselebilir" : "")
                        + ". Engelleri görmez! Kumandayı almak için çubukları bırakıp yeniden itin.";
            } else if (System.currentTimeMillis() < noticeUntil) {
                text = notice;
            } else if (warning.equals("Distance")) {
                text = "UZAKLAŞTI. Biraz daha giderse kendisi eve döner.";
            } else if (warning.equals("Battery") && battery > 20) {
                text = "Pil eve dönüş sınırına yaklaştı. Geri getirin.";
            } else if (battery >= 0 && battery <= 20 && motors) {
                text = "PİL AZ (%" + battery + "): hemen İNİŞ YAP'a basın";
            } else if (!s.getString("refusal").isEmpty()) {
                text = Messages.turkish(s.getString("refusal"));
            } else if (!safeOn && s.getBoolean("waiting_release")) {
                text = "Çubukları bir an bırakın";
            } else if (!s.getString("error").isEmpty()) {
                text = Messages.turkish(s.getString("error"));
            } else {
                text = Messages.turkish(s.getString("status"));
            }
            message.setText(text);
        } catch (org.json.JSONException e) {
            android.util.Log.w("cometa", "state", e);
        }
    }

    /** The bytes as they came: what they mean on a Neo is not known. */
    private static String signalLost(String state) {
        if (state.equals("asked")) return "Neo'ya soruldu, yanıt bekleniyor";
        if (state.equals("none")) return "Bağlantı kopunca ne yaptığı: Neo yanıt vermedi";
        return "Bağlantı kopunca ne yaptığı, Neo'nun ham yanıtı: " + state.replace("answer ", "");
    }

    private static String metres(JSONObject s, String name) throws org.json.JSONException {
        return s.isNull(name) ? "—" : String.format(new Locale("tr"), "%.1f m", s.getDouble(name));
    }

    /** A call, the notification shade or another app: the sticks centre and stay so until released. */
    private void front(boolean on) {
        front = on;
        if (!on) {
            left.centre();
            right.centre();
            takeoffAt = 0;
        }
        if (flying) Core.away(!on);
    }

    @Override
    public void onWindowFocusChanged(boolean focus) {
        super.onWindowFocusChanged(focus);
        front(focus);
        if (focus && getWindow().getInsetsController() != null) {
            getWindow().getInsetsController().hide(WindowInsets.Type.systemBars());
            getWindow().getInsetsController().setSystemBarsBehavior(
                    WindowInsetsController.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE);
        }
    }

    @Override
    protected void onPause() {
        front(false);
        super.onPause();
    }

    @Override
    protected void onResume() {
        super.onResume();
        front(hasWindowFocus());
    }

    @Override
    @SuppressWarnings("deprecation")
    public void onBackPressed() {
        if (cut && ended) {
            end();
            showStart(true);
            message.setText("");
        } else if (flying) message.setText(motors ? "Motorlar dönüyor: önce İNİŞ YAP'a basın" : "Çıkmak için \"Bağlantıyı kes\".");
        else super.onBackPressed();
    }

    @Override
    protected void onDestroy() {
        main.removeCallbacksAndMessages(null);
        if (isFinishing()) end();
        super.onDestroy();
    }

    private int dp(int v) {
        return Math.round(TypedValue.applyDimension(TypedValue.COMPLEX_UNIT_DIP, v, getResources().getDisplayMetrics()));
    }

    private TextView label(int size) {
        TextView t = new TextView(this);
        t.setTextSize(size);
        t.setTextColor(Color.WHITE);
        return t;
    }

    private Button button(String text, int size, int colour, View.OnClickListener click) {
        Button b = new Button(this);
        b.setAllCaps(false);
        b.setText(text);
        b.setTextSize(size);
        b.setTextColor(Color.WHITE);
        b.setBackground(shape(colour));
        if (click != null) b.setOnClickListener(click);
        return b;
    }

    private GradientDrawable shape(int colour) {
        GradientDrawable d = new GradientDrawable();
        d.setColor(colour);
        d.setCornerRadius(dp(10));
        return d;
    }

    private LinearLayout.LayoutParams row(int height) {
        LinearLayout.LayoutParams p = new LinearLayout.LayoutParams(-1, height < 0 ? height : dp(height));
        p.setMargins(0, dp(4), 0, dp(4));
        return p;
    }

    private FrameLayout.LayoutParams at(int width, int height, int gravity, int margin) {
        FrameLayout.LayoutParams p = new FrameLayout.LayoutParams(width, height, gravity);
        p.setMargins(dp(margin), dp(margin), dp(margin), dp(margin));
        return p;
    }
}
