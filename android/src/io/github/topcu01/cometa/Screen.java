package io.github.topcu01.cometa;

import android.content.Context;
import android.media.MediaCodec;
import android.media.MediaFormat;
import android.os.Process;
import android.view.Surface;
import android.view.SurfaceHolder;
import android.view.SurfaceView;

import java.nio.ByteBuffer;

/** The drone's video: the phone decodes it straight onto the screen. */
final class Screen extends SurfaceView implements SurfaceHolder.Callback {
    private volatile Thread thread;
    private volatile int wide = 1280, high = 720;

    Screen(Context context) {
        super(context);
        getHolder().addCallback(this);
    }

    /** The whole picture, as large as it fits. */
    @Override
    protected void onMeasure(int width, int height) {
        int w = MeasureSpec.getSize(width), h = MeasureSpec.getSize(height);
        if (w * high > h * wide) w = h * wide / high;
        else h = w * high / wide;
        setMeasuredDimension(w, h);
    }

    private void size(int w, int h) {
        getHolder().setFixedSize(w, h);
        requestLayout();
    }

    @Override
    public void surfaceCreated(SurfaceHolder holder) {
        Surface surface = holder.getSurface();
        thread = new Thread(() -> run(surface), "video");
        thread.start();
    }

    @Override
    public void surfaceChanged(SurfaceHolder holder, int format, int width, int height) {}

    @Override
    public void surfaceDestroyed(SurfaceHolder holder) {
        Thread old = thread;
        thread = null;
        try {
            old.join(2000);
        } catch (InterruptedException e) {
            Thread.currentThread().interrupt();
        }
    }

    private void run(Surface surface) {
        Process.setThreadPriority(Process.THREAD_PRIORITY_DISPLAY);
        while (thread == Thread.currentThread()) {
            MediaCodec codec = null;
            try {
                codec = MediaCodec.createDecoderByType(MediaFormat.MIMETYPE_VIDEO_HEVC);
                MediaFormat format =
                        MediaFormat.createVideoFormat(MediaFormat.MIMETYPE_VIDEO_HEVC, wide, high);
                format.setInteger(MediaFormat.KEY_LOW_LATENCY, 1);
                format.setInteger(MediaFormat.KEY_PRIORITY, 0);
                codec.configure(format, surface, null, 0);
                codec.start();
                codec.setVideoScalingMode(MediaCodec.VIDEO_SCALING_MODE_SCALE_TO_FIT);
                Core.restartVideo();
                decode(codec);
            } catch (Exception e) {
                android.util.Log.w("cometa", "decoder restarted", e);
                try {
                    Thread.sleep(300);
                } catch (InterruptedException ignored) {
                    return;
                }
            } finally {
                if (codec != null) codec.release();
            }
        }
    }

    private void decode(MediaCodec codec) {
        MediaCodec.BufferInfo info = new MediaCodec.BufferInfo();
        while (thread == Thread.currentThread()) {
            byte[] picture = Core.picture();
            if (picture != null) {
                int in = codec.dequeueInputBuffer(100_000);
                ByteBuffer buffer = in < 0 ? null : codec.getInputBuffer(in);
                if (buffer == null || buffer.capacity() < picture.length) {
                    // One picture lost and the next ones lean on it: start from a whole one.
                    if (in >= 0) codec.queueInputBuffer(in, 0, 0, 0, 0);
                    Core.restartVideo();
                } else {
                    buffer.put(picture);
                    codec.queueInputBuffer(in, 0, picture.length, System.nanoTime() / 1000, 0);
                }
            }
            int out;
            while ((out = codec.dequeueOutputBuffer(info, picture == null ? 0 : 5_000)) != MediaCodec.INFO_TRY_AGAIN_LATER) {
                if (out == MediaCodec.INFO_OUTPUT_FORMAT_CHANGED) {
                    MediaFormat f = codec.getOutputFormat();
                    boolean crop = f.containsKey("crop-right") && f.containsKey("crop-bottom");
                    int w = crop ? f.getInteger("crop-right") + 1 - f.getInteger("crop-left")
                            : f.getInteger(MediaFormat.KEY_WIDTH);
                    int h = crop ? f.getInteger("crop-bottom") + 1 - f.getInteger("crop-top")
                            : f.getInteger(MediaFormat.KEY_HEIGHT);
                    android.util.Log.i("cometa", "video " + w + "x" + h);
                    if (w != wide || h != high) {
                        // Set up for another size, some decoders do not fill the screen.
                        wide = w;
                        high = h;
                        post(() -> size(w, h));
                        return;
                    }
                } else if (out >= 0) {
                    codec.releaseOutputBuffer(out, true);
                    Core.painted();
                }
            }
        }
    }
}
