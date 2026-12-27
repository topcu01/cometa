package io.github.topcu01.cometa;

/** The flight core of Cometa (crates/android). */
final class Core {
    static {
        System.loadLibrary("cometa_android");
    }

    static native void home(String dir);
    static native void start(String ip, int port, String flights);
    static native void stop();
    static native void sticks(float lx, float ly, float rx, float ry, boolean held);
    static native void safe(boolean on);
    static native void away(boolean on);
    static native void takeoff();
    static native void land();
    static native void goHome();
    static native void stopHome();
    static native void askSignalLost();
    static native void homeRules(boolean auto, float reservePct, float factor, float metres);
    static native void weakSignal(boolean weak);
    static native byte[] picture();
    static native void restartVideo();
    static native void painted();
    static native String state();
    static native void notified(byte[] data);
    static native void cancelPairing();
    static native String pair(Object link, int max);

    private Core() {}
}
