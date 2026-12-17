package com.linkme.attended;

/**
 * Local, immutable chart overlays only. There is no cursor or OS input.
 * A fresh snapshot from the policy gate is required for every change.
 */
final class ChartMark {
    enum Phase { CLEAR, FIRST, SECOND, TOO_SMALL, POINT, OUTLINE }

    static final ChartMark EMPTY = new ChartMark();
    final Phase phase;
    final int x, y, right, bottom;
    private final long generation, epoch, touched, deadline;

    private ChartMark() {
        phase = Phase.CLEAR;
        generation = epoch = touched = deadline = 0;
        x = y = right = bottom = 0;
    }

    private ChartMark(Phase phase, Gate.Snapshot session, long now, long deadline,
                      int x, int y, int right, int bottom) {
        this.phase = phase;
        this.generation = session.generation;
        this.epoch = session.viewEpoch;
        this.touched = now;
        this.deadline = deadline;
        this.x = x;
        this.y = y;
        this.right = right;
        this.bottom = bottom;
    }

    boolean drafting() {
        return phase == Phase.FIRST || phase == Phase.SECOND || phase == Phase.TOO_SMALL;
    }

    private static boolean samePicture(Gate.Snapshot drawn, Gate.Snapshot current) {
        return drawn != null && current != null && drawn.viewerVisible() && current.viewerVisible() &&
               current.remaining > 0 && drawn.generation == current.generation && drawn.viewEpoch == current.viewEpoch;
    }

    private static long limit(Gate.Snapshot session, long now, long maximum) {
        long duration = Math.min(session.remaining, maximum);
        return now < 0 || now > Long.MAX_VALUE - duration ? 0 : now + duration;
    }

    ChartMark at(Gate.Snapshot session, long now) {
        return this != EMPTY && session != null && session.viewerVisible() && session.remaining > 0 &&
               generation == session.generation && epoch == session.viewEpoch && now >= touched && now < deadline
               ? this : EMPTY;
    }

    ChartMark toggle(Gate.Snapshot drawn, Gate.Snapshot session, long now) {
        ChartMark active = at(session, now);
        if (!samePicture(drawn, session)) return active;
        if (drafting()) return EMPTY;
        long until = limit(session, now, 20_000);
        return until == 0 ? EMPTY : new ChartMark(Phase.FIRST, session, now, until, 0, 0, 0, 0);
    }

    // Integer thousandths of the visible chart, not screen coordinates.
    ChartMark tap(Gate.Snapshot drawn, Gate.Snapshot session, long now, int px, int py) {
        ChartMark active = at(session, now);
        if (!samePicture(drawn, session) || px < 0 || py < 0 || px > 1000 || py > 1000) return active;
        if (drafting() && active == EMPTY) return EMPTY;
        if (active.phase == Phase.FIRST) {
            return new ChartMark(Phase.SECOND, session, now, deadline, px, py, 0, 0);
        }
        if (active.drafting()) {
            if (Math.abs(px - x) < 20 || Math.abs(py - y) < 20) {
                return new ChartMark(Phase.TOO_SMALL, session, now, deadline, x, y, 0, 0);
            }
            long until = limit(session, now, 4_000);
            return until == 0 ? EMPTY : new ChartMark(Phase.OUTLINE, session, now, until,
                    Math.min(x, px), Math.min(y, py), Math.max(x, px), Math.max(y, py));
        }
        long until = limit(session, now, 1_600);
        return until == 0 ? EMPTY : new ChartMark(Phase.POINT, session, now, until, px, py, 0, 0);
    }
}
