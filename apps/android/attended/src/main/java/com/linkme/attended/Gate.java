package com.linkme.attended;

/**
 * Single-activity, offline-only presenter. The host application loads the JNI
 * library first. All policy decisions and deadlines live in the Rust reducer.
 * UI callbacks must return the generation they were created for.
 */
final class Gate implements AutoCloseable {
    static final int HOST = 0, VIEWER = 1, SYSTEM = 2;
    static final int INVITE = 0, JOIN = 1, ACCEPT = 2, HOST_OK = 3, VIEWER_OK = 4,
        START = 5, PAUSE = 6, END = 7, DECLINE = 8, MISMATCH = 10, LOST = 11;
    private static final int TICK = -1, DISCONNECTED = 12;

    // Package visibility permits direct JNI contract checks on a JVM.
    native long open();
    native long update(long handle, int actor, int event, long nowMs);
    native void dispose(long handle);
    native int step(int state, int actor, int event);

    static final class Snapshot {
        final long generation;
        final int state;
        final long remaining;
        Snapshot(long generation, int state, long remaining) {
            this.generation = generation;
            this.state = state;
            this.remaining = remaining;
        }
        boolean active() { return state >= 1 && state <= 7; }
    }

    private long handle;
    private Snapshot latest;
    private boolean closed;

    Gate() { begin(); }
    private void begin() {
        handle = open();
        latest = new Snapshot(handle, handle > 0 ? 0 : DISCONNECTED, 0);
    }
    Snapshot snapshot() { return latest; }

    Snapshot reset(long expected) {
        if (!closed && expected == handle && latest.state >= 8) {
            if (handle > 0) dispose(handle);
            begin();
        }
        return latest;
    }
    Snapshot tick(long now) {
        return latest.active() ? apply(handle, SYSTEM, TICK, now) : latest;
    }
    Snapshot background(long now) {
        return latest.active() ? apply(handle, SYSTEM, LOST, now) : latest;
    }
    Snapshot apply(long expected, int role, int action, long now) {
        if (closed || handle <= 0 || expected != handle || latest.state >= 8) return latest;
        long packed = update(handle, role, action, now);
        if (packed < 0) {
            // Rejected input is not a state update. Re-read policy before drawing.
            packed = update(handle, SYSTEM, TICK, now);
        }
        int next = (int) (packed >> 32);
        if (packed < 0 || next > DISCONNECTED) {
            dispose(handle);
            handle = 0;
            latest = new Snapshot(0, DISCONNECTED, 0);
        } else {
            latest = new Snapshot(handle, next, packed & 0xffffffffL);
        }
        return latest;
    }
    @Override public void close() {
        if (!closed && handle > 0) dispose(handle);
        handle = 0;
        closed = true;
        latest = new Snapshot(0, DISCONNECTED, 0);
    }
}
