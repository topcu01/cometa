package io.github.topcu01.cometa;

import android.annotation.SuppressLint;
import android.bluetooth.BluetoothAdapter;
import android.bluetooth.BluetoothDevice;
import android.bluetooth.BluetoothGatt;
import android.bluetooth.BluetoothGattCallback;
import android.bluetooth.BluetoothGattCharacteristic;
import android.bluetooth.BluetoothGattDescriptor;
import android.bluetooth.BluetoothGattService;
import android.bluetooth.BluetoothManager;
import android.bluetooth.BluetoothProfile;
import android.bluetooth.BluetoothStatusCodes;
import android.bluetooth.le.BluetoothLeScanner;
import android.bluetooth.le.ScanCallback;
import android.bluetooth.le.ScanResult;
import android.bluetooth.le.ScanSettings;
import android.content.Context;
import android.content.SharedPreferences;
import android.net.ConnectivityManager;
import android.net.MacAddress;
import android.net.Network;
import android.net.NetworkCapabilities;
import android.net.NetworkRequest;
import android.net.wifi.WifiManager;
import android.net.wifi.WifiNetworkSpecifier;
import android.os.Build;
import android.os.Handler;
import android.os.Looper;

import org.json.JSONObject;

import java.util.HashMap;
import java.util.Locale;
import java.util.Map;
import java.util.UUID;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.TimeUnit;

/**
 * Finds the pilot's own Neo over Bluetooth, asks it for its Wi-Fi and joins it.
 *
 * <p>The first pairing needs the button of the drone, so nobody else's gets in by accident. From
 * then on the app remembers that drone and looks for no other.
 */
@SuppressLint("MissingPermission")
final class Drone {
    interface Listener {
        void stage(String text);
        void joined();
        void lost();
        void failed(String why);
    }

    private static final UUID SERVICE = shortId(0xFFF0), NOTIFY = shortId(0xFFF4), WRITE = shortId(0xFFF5),
            CONFIG = shortId(0x2902);

    private final Context context;
    private final SharedPreferences saved;
    private final ConnectivityManager networks;
    private final Handler main = new Handler(Looper.getMainLooper());
    private final Listener listener;
    private ConnectivityManager.NetworkCallback joining;
    private volatile boolean closed;
    private boolean everJoined;

    Drone(Context context, Listener listener) {
        this.context = context;
        this.listener = listener;
        saved = context.getSharedPreferences("drone", Context.MODE_PRIVATE);
        networks = context.getSystemService(ConnectivityManager.class);
    }

    private static UUID shortId(int id) {
        return UUID.fromString(String.format(Locale.ROOT, "0000%04x-0000-1000-8000-00805f9b34fb", id));
    }

    static boolean known(Context context) {
        return context.getSharedPreferences("drone", Context.MODE_PRIVATE).contains("address");
    }

    static void forget(Context context) {
        context.getSharedPreferences("drone", Context.MODE_PRIVATE).edit().clear().apply();
    }

    void connect() {
        new Thread(() -> {
            try {
                BluetoothDevice device = find();
                if (closed) return;
                JSONObject wifi = pair(device);
                if (closed) return;
                saved.edit().putString("address", device.getAddress()).apply();
                main.post(() -> join(wifi));
            } catch (Exception e) {
                String why = e.getMessage() == null ? "Bağlantı kurulamadı" : e.getMessage();
                if (!closed) main.post(() -> listener.failed(why));
            }
        }, "pairing").start();
    }

    void close() {
        closed = true;
        Core.cancelPairing();
        if (joining != null) {
            networks.unregisterNetworkCallback(joining);
            joining = null;
        }
        networks.bindProcessToNetwork(null);
    }

    private void say(String text) {
        main.post(() -> {
            if (!closed) listener.stage(text);
        });
    }

    private BluetoothDevice find() throws Exception {
        BluetoothManager manager = context.getSystemService(BluetoothManager.class);
        BluetoothAdapter adapter = manager == null ? null : manager.getAdapter();
        BluetoothLeScanner scanner = adapter == null ? null : adapter.getBluetoothLeScanner();
        if (scanner == null) throw new Exception("Telefonun Bluetooth'u kapalı. Açıp yeniden deneyin.");
        String own = saved.getString("address", null);
        say(own == null ? "Neo aranıyor" : "Kendi Neo'nuz aranıyor");
        Map<String, BluetoothDevice> found = new HashMap<>();
        CountDownLatch done = new CountDownLatch(1);
        ScanCallback callback = new ScanCallback() {
            @Override
            public void onScanResult(int type, ScanResult result) {
                BluetoothDevice device = result.getDevice();
                String name = result.getScanRecord() == null ? null : result.getScanRecord().getDeviceName();
                String upper = name == null ? "" : name.trim().toUpperCase(Locale.ROOT);
                boolean match = own != null
                        ? own.equals(device.getAddress())
                        : upper.startsWith("DJI") && upper.contains("NEO");
                if (!match) return;
                synchronized (found) {
                    found.put(device.getAddress(), device);
                }
                if (own != null) done.countDown();
            }

            @Override
            public void onScanFailed(int error) {
                done.countDown();
            }
        };
        scanner.startScan(null,
                new ScanSettings.Builder().setScanMode(ScanSettings.SCAN_MODE_LOW_LATENCY).build(), callback);
        try {
            // Without a drone of its own it listens to the end, to see whether there are several.
            for (int i = 0; i < 80 && !closed; i++) {
                if (done.await(100, TimeUnit.MILLISECONDS)) break;
            }
        } finally {
            scanner.stopScan(callback);
        }
        synchronized (found) {
            if (found.isEmpty()) {
                throw new Exception(own == null
                        ? "Neo bulunamadı. Açık ve yakında olduğundan emin olun."
                        : "Kendi Neo'nuz bulunamadı. Açık ve yakında olduğundan emin olun.");
            }
            if (found.size() > 1) {
                throw new Exception("Yakında birden çok Neo var. Diğerlerini kapatın, sonra yeniden deneyin.");
            }
            return found.values().iterator().next();
        }
    }

    private JSONObject pair(BluetoothDevice device) throws Exception {
        say("Bluetooth ile bağlanılıyor");
        Link link = new Link();
        BluetoothGatt gatt = device.connectGatt(context, false, link, BluetoothDevice.TRANSPORT_LE);
        try {
            if (!link.ready.await(20, TimeUnit.SECONDS) || !link.usable) {
                throw new Exception("Neo Bluetooth'a yanıt vermedi. Kapatıp açın ve yeniden deneyin.");
            }
            JSONObject answer = new JSONObject(Core.pair(link, link.mtu - 3));
            if (answer.has("error")) {
                android.util.Log.w("cometa", "pairing failed");
                throw new Exception("Eşleştirme tamamlanmadı. Neo'nun düğmesine 2-3 saniye basıp yeniden deneyin.");
            }
            return answer;
        } finally {
            gatt.disconnect();
            gatt.close();
        }
    }

    /** What the core calls while it pairs. */
    final class Link extends BluetoothGattCallback {
        final CountDownLatch ready = new CountDownLatch(1);
        volatile boolean usable;
        volatile int mtu = 23;
        private BluetoothGatt gatt;
        private BluetoothGattCharacteristic writer;

        public boolean write(byte[] data) {
            if (Build.VERSION.SDK_INT >= 33) {
                return gatt.writeCharacteristic(writer, data,
                        BluetoothGattCharacteristic.WRITE_TYPE_NO_RESPONSE) == BluetoothStatusCodes.SUCCESS;
            }
            writer.setWriteType(BluetoothGattCharacteristic.WRITE_TYPE_NO_RESPONSE);
            writer.setValue(data);
            return gatt.writeCharacteristic(writer);
        }

        public void stage(String stage) {
            switch (stage) {
                case "ble_pair": say("Eşleştiriliyor"); break;
                case "ble_retry": say("Neo yanıt vermedi, yeniden deneniyor"); break;
                case "ble_button": say("Neo'nun düğmesine 2-3 saniye basılı tutun"); break;
                case "ble_approved": say("Eşleşti"); break;
                default: break;
            }
        }

        @Override
        public void onConnectionStateChange(BluetoothGatt g, int status, int state) {
            gatt = g;
            if (state == BluetoothProfile.STATE_CONNECTED) {
                g.requestMtu(517);
            } else if (state == BluetoothProfile.STATE_DISCONNECTED) {
                usable = false;
                ready.countDown();
                Core.cancelPairing();
            }
        }

        @Override
        public void onMtuChanged(BluetoothGatt g, int size, int status) {
            if (status == BluetoothGatt.GATT_SUCCESS) mtu = size;
            g.discoverServices();
        }

        @Override
        public void onServicesDiscovered(BluetoothGatt g, int status) {
            BluetoothGattService service = g.getService(SERVICE);
            BluetoothGattCharacteristic notify = service == null ? null : service.getCharacteristic(NOTIFY);
            writer = service == null ? null : service.getCharacteristic(WRITE);
            BluetoothGattDescriptor config = notify == null ? null : notify.getDescriptor(CONFIG);
            if (writer == null || config == null) {
                ready.countDown();
                return;
            }
            g.setCharacteristicNotification(notify, true);
            if (Build.VERSION.SDK_INT >= 33) {
                g.writeDescriptor(config, BluetoothGattDescriptor.ENABLE_NOTIFICATION_VALUE);
            } else {
                config.setValue(BluetoothGattDescriptor.ENABLE_NOTIFICATION_VALUE);
                g.writeDescriptor(config);
            }
        }

        @Override
        public void onDescriptorWrite(BluetoothGatt g, BluetoothGattDescriptor d, int status) {
            usable = status == BluetoothGatt.GATT_SUCCESS;
            ready.countDown();
        }

        @Override
        @SuppressWarnings("deprecation")
        public void onCharacteristicChanged(BluetoothGatt g, BluetoothGattCharacteristic c) {
            if (Build.VERSION.SDK_INT < 33) Core.notified(c.getValue());
        }

        @Override
        public void onCharacteristicChanged(BluetoothGatt g, BluetoothGattCharacteristic c, byte[] value) {
            Core.notified(value);
        }
    }

    /** Joins that network and no other: the name, the key and the drone's own radio address. */
    private void join(JSONObject wifi) {
        if (closed) return;
        listener.stage("Neo'nun Wi-Fi ağına giriliyor");
        WifiNetworkSpecifier.Builder own = new WifiNetworkSpecifier.Builder()
                .setSsid(wifi.optString("ssid"))
                .setWpa2Passphrase(wifi.optString("passphrase"))
                .setIsHiddenSsid(true);
        String mac = wifi.optString("mac");
        if (!mac.isEmpty()) own.setBssid(MacAddress.fromString(mac.toLowerCase(Locale.ROOT)));
        NetworkRequest request = new NetworkRequest.Builder()
                .addTransportType(NetworkCapabilities.TRANSPORT_WIFI)
                .removeCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET)
                .setNetworkSpecifier(own.build())
                .build();
        joining = new ConnectivityManager.NetworkCallback() {
            @Override
            public void onAvailable(Network network) {
                // Only this app goes through the drone; the rest of the phone keeps its Internet.
                networks.bindProcessToNetwork(network);
                everJoined = true;
                listener.joined();
            }

            @Override
            public void onCapabilitiesChanged(Network network, NetworkCapabilities now) {
                signal(context, now, 1);
            }

            @Override
            public void onLost(Network network) {
                Core.weakSignal(false); // the core sees the silence itself
                listener.lost();
                again(wifi);
            }

            @Override
            public void onUnavailable() {
                if (everJoined) again(wifi);
                else listener.failed("Neo'nun Wi-Fi ağına girilemedi. Yaklaşıp yeniden deneyin.");
            }
        };
        networks.requestNetwork(request, joining, main, 40_000);
    }

    /**
     * Weak is one bar or none. Android only tells of a change of bars, so the limit has to be
     * one of its own steps: with any other the last word would stay when the signal is good again.
     */
    static void signal(Context context, NetworkCapabilities now, int weakBars) {
        int dbm = now.getSignalStrength();
        WifiManager wifi = context.getSystemService(WifiManager.class);
        Core.weakSignal(dbm != NetworkCapabilities.SIGNAL_STRENGTH_UNSPECIFIED
                && wifi.calculateSignalLevel(dbm) <= weakBars);
    }

    private void again(JSONObject wifi) {
        ConnectivityManager.NetworkCallback old = joining;
        joining = null;
        if (old != null) networks.unregisterNetworkCallback(old);
        main.postDelayed(() -> join(wifi), 1000);
    }
}
