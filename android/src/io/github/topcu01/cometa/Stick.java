package io.github.topcu01.cometa;

import android.content.Context;
import android.graphics.Canvas;
import android.graphics.Paint;
import android.view.MotionEvent;
import android.view.View;

/** A stick on the screen. Letting go, or losing the touch in any way, centres it. */
final class Stick extends View {
    volatile float x, y;
    volatile boolean held;
    private final Paint paint = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final String up, side;

    Stick(Context context, String up, String side) {
        super(context);
        this.up = up;
        this.side = side;
        setContentDescription(up + ", " + side);
    }

    void centre() {
        x = y = 0;
        held = false;
        invalidate();
    }

    @Override
    public boolean onTouchEvent(MotionEvent e) {
        if (!isEnabled()) {
            centre();
            return true;
        }
        switch (e.getActionMasked()) {
            case MotionEvent.ACTION_DOWN:
            case MotionEvent.ACTION_MOVE:
                float r = radius();
                float dx = (e.getX() - getWidth() / 2f) / r, dy = (getHeight() / 2f - e.getY()) / r;
                x = Math.max(-1, Math.min(1, dx));
                y = Math.max(-1, Math.min(1, dy));
                held = true;
                invalidate();
                return true;
            default:
                centre();
                return true;
        }
    }

    @Override
    protected void onWindowVisibilityChanged(int visibility) {
        super.onWindowVisibilityChanged(visibility);
        centre();
    }

    private float radius() {
        return Math.min(getWidth(), getHeight()) * 0.34f;
    }

    @Override
    protected void onDraw(Canvas c) {
        float cx = getWidth() / 2f, cy = getHeight() / 2f, r = radius();
        paint.setStyle(Paint.Style.FILL);
        paint.setColor(0x66000000);
        c.drawCircle(cx, cy, r * 1.25f, paint);
        paint.setStyle(Paint.Style.STROKE);
        paint.setStrokeWidth(r * 0.03f);
        paint.setColor(isEnabled() ? 0xCCFFFFFF : 0x66FFFFFF);
        c.drawCircle(cx, cy, r * 1.25f, paint);
        paint.setStyle(Paint.Style.FILL);
        paint.setTextAlign(Paint.Align.CENTER);
        paint.setTextSize(r * 0.2f);
        c.drawText(up, cx, cy - r * 0.92f, paint);
        c.drawText(side, cx, cy + r * 1.06f, paint);
        c.drawCircle(cx + x * r, cy - y * r, r * 0.42f, paint);
    }
}
