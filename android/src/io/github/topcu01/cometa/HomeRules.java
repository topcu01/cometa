package io.github.topcu01.cometa;

import android.app.Activity;
import android.app.AlertDialog;
import android.content.Context;
import android.content.SharedPreferences;
import android.text.InputType;
import android.widget.CheckBox;
import android.widget.EditText;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.TextView;

import java.util.Locale;

/** When the Neo turns back by itself. The core brings what is out of range into it. */
final class HomeRules {
    private static final String[] KEYS = {"reserve", "factor", "metres"};
    private static final float[] USUAL = {10, 1.3f, 40};
    private static final String[] NAMES = {
        "Eve indiğinde kalacak pil, % (olağan 10; 5-40)",
        "Dönüş yolu için güvenlik katsayısı (olağan 1,3; 1-3)",
        "Bu uzaklığı geçince eve dön, metre (olağan 40; 15-200)",
    };

    private final Activity screen;
    private final SharedPreferences saved;

    HomeRules(Activity screen) {
        this.screen = screen;
        saved = screen.getSharedPreferences("home", Context.MODE_PRIVATE);
    }

    void tell() {
        Core.homeRules(saved.getBoolean("auto", true), value(0), value(1), value(2));
    }

    private float value(int i) {
        return saved.getFloat(KEYS[i], USUAL[i]);
    }

    void ask() {
        LinearLayout rows = new LinearLayout(screen);
        rows.setOrientation(LinearLayout.VERTICAL);
        int edge = Math.round(20 * screen.getResources().getDisplayMetrics().density);
        rows.setPadding(edge, edge / 2, edge, 0);
        CheckBox auto = new CheckBox(screen);
        auto.setText("Pil azalınca, çok uzaklaşınca ya da bağlantı zayıflayınca kendisi eve dönsün");
        auto.setChecked(saved.getBoolean("auto", true));
        rows.addView(auto);
        EditText[] fields = new EditText[KEYS.length];
        for (int i = 0; i < KEYS.length; i++) {
            TextView name = new TextView(screen);
            name.setText(NAMES[i]);
            fields[i] = new EditText(screen);
            fields[i].setInputType(InputType.TYPE_CLASS_PHONE);
            fields[i].setText(String.format(Locale.ROOT, "%s", value(i)).replaceAll("\\.0$", "").replace('.', ','));
            name.setLabelFor(fields[i].getId());
            rows.addView(name);
            rows.addView(fields[i]);
        }
        ScrollView all = new ScrollView(screen);
        all.addView(rows);
        new AlertDialog.Builder(screen)
                .setTitle("Eve dönüş ayarları")
                .setView(all)
                .setPositiveButton("Kaydet", (d, which) -> {
                    SharedPreferences.Editor edit = saved.edit().putBoolean("auto", auto.isChecked());
                    for (int i = 0; i < KEYS.length; i++) {
                        try {
                            edit.putFloat(KEYS[i], Float.parseFloat(fields[i].getText().toString().trim().replace(',', '.')));
                        } catch (NumberFormatException e) {
                            edit.remove(KEYS[i]); // back to the usual value
                        }
                    }
                    edit.apply();
                })
                .setNeutralButton("Olağan değerler", (d, which) -> saved.edit().clear().apply())
                .setNegativeButton("Vazgeç", null)
                .show();
    }
}
