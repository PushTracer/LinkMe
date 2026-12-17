package com.linkme.attended;

/**
 * Single-activity, offline-only presenter. Rust owns session state and expiry.
 * A shorter, independently revocable draft binds its confirmation to one
 * presentation generation. The application never persists a live grant.
 */
final class Gate implements AutoCloseable {
    static final int HOST = 0, VIEWER = 1, SYSTEM = 2;
    static final int INVITE = 0, JOIN = 1, ACCEPT = 2, HOST_OK = 3, VIEWER_OK = 4,
        START = 5, PAUSE = 6, END = 7, DECLINE = 8, MISMATCH = 10, LOST = 11;
    private static final int TICK = -1, CONNECTED = 6, SHARING = 7, DISCONNECTED = 12;
    private static final long PREVIEW_MS = 30_000, REVIEW_MS = 1_000;

    // JNI contract checks exercise these exact symbols on the JVM.
    native long open();
    native long update(long handle, int actor, int event, long nowMs);
    native void dispose(long handle);
    native int step(int state, int actor, int event);

    /** Training examples only. Never used as a real credential or exported. */
    static final class Example {
        final String sharer, viewer;
        final boolean mismatch;
        Example(boolean different) {
            int n = java.util.concurrent.ThreadLocalRandom.current().nextInt(10_000_000, 100_000_000);
            int other = different ? n - n % 10 + (n + 1) % 10 : n;
            sharer = java.lang.String.format(java.util.Locale.ROOT, "%04d  %04d", n / 10000, n % 10000);
            viewer = java.lang.String.format(java.util.Locale.ROOT, "%04d  %04d", other / 10000, other % 10000);
            mismatch = !sharer.equals(viewer);
        }
    }

    static final class Snapshot {
        final long generation, viewEpoch, remaining, previewRemaining;
        final int state;
        final boolean previewTimedOut, canConfirm;
        final Example example;
        Snapshot(long generation, long viewEpoch, int state, long remaining,
                 long previewRemaining, boolean previewTimedOut) {
            this(generation, viewEpoch, state, remaining, previewRemaining, previewTimedOut, false, null);
        }
        Snapshot(long generation, long viewEpoch, int state, long remaining,
                 long previewRemaining, boolean previewTimedOut, boolean canConfirm, Example example) {
            this.canConfirm = canConfirm;
            this.example = example;
            this.generation = generation;
            this.viewEpoch = viewEpoch;
            this.state = state;
            this.remaining = remaining;
            this.previewRemaining = previewRemaining;
            this.previewTimedOut = previewTimedOut;
        }
        boolean active() { return state >= 1 && state <= SHARING; }
        boolean previewing() { return state == CONNECTED && previewRemaining > 0; }
        boolean viewerVisible() { return state == SHARING; }
    }

    private long handle, viewEpoch, draftUntil, reviewAt;
    private Example exercise;
    private Snapshot latest;
    private boolean closed, draftExpired;

    Gate() { begin(); }

    private void begin() {
        handle = open();
        exercise = null;
        clearDraft(false);
        latest = new Snapshot(handle, viewEpoch, handle > 0 ? 0 : DISCONNECTED, 0, 0, false);
    }

    private void clearDraft(boolean expired) {
        draftUntil = 0;
        reviewAt = 0;
        draftExpired = expired;
        viewEpoch++;
    }

    Snapshot snapshot() { return latest; }

    private boolean fresh(Snapshot drawn) {
        return drawn != null && !closed && handle > 0 && drawn.generation == handle &&
               drawn.viewEpoch == latest.viewEpoch && drawn.state == latest.state;
    }

    Snapshot reset(long expected) {
        if (!closed && expected == handle && latest.state >= 8) {
            if (handle > 0) dispose(handle);
            begin();
        }
        return latest;
    }

    Snapshot tick(long now) {
        return latest.active() ? transition(SYSTEM, TICK, now) : latest;
    }

    Snapshot background(long now) {
        return latest.active() ? transition(SYSTEM, LOST, now) : latest;
    }

    Snapshot practiceMismatch(Snapshot drawn, long now) {
        if (!fresh(drawn) || latest.state != 0) return tick(now);
        exercise = new Example(true);
        return transition(HOST, INVITE, now);
    }

    Snapshot apply(long expected, int role, int action, long now) {
        if (closed || handle <= 0 || expected != handle || latest.state >= 8) return latest;
        // A session handle is never sufficient to present a draft.
        if (action == START) return tick(now);
        if (action == INVITE && role == HOST && latest.state == 0) exercise = new Example(false);
        // Even an accidental "match" cannot grant this exercise access.
        if ((role == HOST && action == HOST_OK || role == VIEWER && action == VIEWER_OK)
                && (exercise == null || exercise.mismatch)) {
            return transition(role, MISMATCH, now);
        }
        return transition(role, action, now);
    }

    Snapshot action(Snapshot drawn, int role, int event, long now) {
        if (drawn == null || drawn.generation != handle) return latest;
        // Stop is fail-safe even if the display changed as it was tapped.
        if (event != END && !fresh(drawn)) return tick(now);
        return apply(drawn.generation, role, event, now);
    }

    Snapshot preview(Snapshot drawn, long now) {
        tick(now);
        if (!fresh(drawn) || latest.state != CONNECTED || latest.previewing()) return latest;
        long duration = Math.min(PREVIEW_MS, latest.remaining);
        if (duration <= 0 || now > Long.MAX_VALUE - duration) return background(now);
        clearDraft(false);
        draftUntil = now + duration;
        return tick(now);
    }

    Snapshot cancel(Snapshot drawn, long now) {
        tick(now);
        if (!fresh(drawn) || !latest.previewing()) return latest;
        clearDraft(false);
        return tick(now);
    }

    Snapshot previewDisplayed(Snapshot drawn, long now) {
        tick(now);
        if (!fresh(drawn) || !latest.previewing() || reviewAt != 0) return latest;
        if (now > Long.MAX_VALUE - REVIEW_MS) return background(now);
        reviewAt = now + REVIEW_MS;
        return latest;
    }

    Snapshot previewHidden(Snapshot drawn, long now) {
        tick(now);
        // Scrolling away before the review interval finishes cancels that
        // interval. Once reviewed, large-font users may scroll to the button.
        if (fresh(drawn) && latest.previewing() && !latest.canConfirm) reviewAt = 0;
        return latest;
    }

    Snapshot confirm(Snapshot drawn, long now) {
        tick(now);
        if (!fresh(drawn) || !latest.previewing() || !drawn.previewing()
                || !latest.canConfirm || !drawn.canConfirm) return latest;
        return transition(HOST, START, now);
    }

    private Snapshot transition(int role, int action, long now) {
        long packed = update(handle, role, action, now);
        if (packed < 0) {
            // Rejected input is not a state update. Re-read policy before drawing.
            packed = update(handle, SYSTEM, TICK, now);
        }
        int next = (int) (packed >> 32);
        if (packed < 0 || next > DISCONNECTED) {
            dispose(handle);
            handle = 0;
            exercise = null;
            clearDraft(false);
            latest = new Snapshot(0, viewEpoch, DISCONNECTED, 0, 0, false);
        } else {
            if (next != latest.state) clearDraft(false);
            else if (draftUntil != 0 && now >= draftUntil) clearDraft(true);
            if (next >= CONNECTED) exercise = null;
            latest = new Snapshot(handle, viewEpoch, next, packed & 0xffffffffL,
                    draftUntil == 0 ? 0 : draftUntil - now, draftExpired,
                    draftUntil > now && reviewAt > 0 && now >= reviewAt,
                    next >= 3 && next <= 5 ? exercise : null);
        }
        return latest;
    }

    @Override public void close() {
        if (!closed && handle > 0) dispose(handle);
        handle = 0;
        exercise = null;
        closed = true;
        clearDraft(false);
        latest = new Snapshot(0, viewEpoch, DISCONNECTED, 0, 0, false);
    }
}
