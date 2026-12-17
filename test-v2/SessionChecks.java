package com.linkme.attended;

/** Offline JVM smoke test of the exact JNI symbol used by the preview.
 * No Android framework, device, network or user data is involved.
 */
public final class SessionChecks {
    private final Gate gate = new Gate();
    private int step(int phase, int role, int action) { return gate.step(phase,role,action); }
    private long open() { return gate.open(); }
    private long update(long handle,int role,int event,long now) { return gate.update(handle,role,event,now); }
    private void dispose(long handle) { gate.dispose(handle); }
    private int expect(int actual, int expected) {
        if (actual != expected) throw new AssertionError("Expected " + expected + ", got " + actual);
        return actual;
    }
    private void snapshot(long handle, int role, int event, long now, int phase, int remaining) {
        long result=update(handle,role,event,now);
        expect((int)(result >> 32),phase);
        expect((int)(result & 0xffffffffL),remaining);
    }
    private void lifecycle() {
        long h=open();
        if (h<=0) throw new AssertionError("Handle allocation failed");
        snapshot(h,2,-1,0,0,0);
        snapshot(h,0,0,10,1,120000);
        snapshot(h,1,1,20,2,60000);
        snapshot(h,0,2,30,3,60000);
        snapshot(h,1,4,40,5,59990);
        snapshot(h,0,3,50,6,1800000);
        snapshot(h,0,5,60,7,1799990);
        snapshot(h,0,6,70,6,1799980);
        snapshot(h,0,5,80,7,1799970);
        snapshot(h,2,11,90,12,0);
        snapshot(h,0,5,100,12,0);
        dispose(h);
        if(update(h,0,0,110)!=-1L) throw new AssertionError("Released handle worked");
        for(int i=0;i<200;i++){
            long next=open();
            if(next<=h) throw new AssertionError("Generation reused");
            snapshot(next,0,0,10,1,120000);
            snapshot(next,1,1,120010,10,0);
            dispose(next);h=next;
        }
        System.out.println("JNI_LIFECYCLE_OK");
    }
    private void presenter() {
        long first = gate.snapshot().generation;
        expect(gate.apply(first,Gate.HOST,Gate.INVITE,1).state,1);
        expect(gate.reset(first).state,1);
        expect(gate.apply(first,Gate.VIEWER,Gate.ACCEPT,2).state,1);
        expect(gate.background(3).state,12);
        expect(gate.apply(first,Gate.HOST,Gate.INVITE,4).state,12);
        long second=gate.reset(first).generation;
        if(second<=first) throw new AssertionError("No fresh generation");
        expect(gate.apply(first,Gate.HOST,Gate.INVITE,5).state,0);
        expect(gate.apply(second,Gate.HOST,Gate.INVITE,10).state,1);
        expect(gate.tick(120010).state,10);
        gate.close();
        expect(gate.apply(second,Gate.HOST,Gate.INVITE,120020).state,12);
        expect(gate.reset(0).state,12);
        System.out.println("ANDROID_PRESENTER_OK");
    }
    private Gate.Snapshot verified(Gate model, long now) {
        Gate.Snapshot s = model.snapshot();
        s = model.action(s, Gate.HOST, Gate.INVITE, now);
        s = model.action(s, Gate.VIEWER, Gate.JOIN, now+1);
        s = model.action(s, Gate.HOST, Gate.ACCEPT, now+2);
        if (s.example == null || s.example.mismatch || !s.example.sharer.equals(s.example.viewer))
            throw new AssertionError("Expected matching examples");
        s = model.action(s, Gate.VIEWER, Gate.VIEWER_OK, now+3);
        expect(model.preview(s, now+3).state, 5);
        if (model.snapshot().previewing()) throw new AssertionError("Premature draft");
        s = model.action(s, Gate.HOST, Gate.HOST_OK, now+4);
        expect(s.state, 6);
        return s;
    }
    private static void hidden(Gate.Snapshot s) {
        if (s.previewing() || s.viewerVisible() || s.previewRemaining != 0)
            throw new AssertionError("Expected a clean view");
    }
    private void drafts() {
        try (Gate g = new Gate()) {
            Gate.Snapshot ready = verified(g, 0);
            hidden(g.apply(ready.generation, Gate.HOST, Gate.START, 5));
            hidden(g.confirm(ready, 6));
            Gate.Snapshot draft1 = g.preview(ready, 10);
            if (!draft1.previewing() || draft1.viewerVisible() || draft1.previewRemaining != 30000)
                throw new AssertionError("Local-only draft required");
            expect((int)g.preview(draft1, 100).previewRemaining, 29910);
            hidden(g.cancel(draft1, 101));
            hidden(g.confirm(draft1, 102));
            Gate.Snapshot draft2 = g.preview(g.snapshot(), 200);
            if (!g.confirm(draft1, 210).previewing()) throw new AssertionError("Old confirm won");
            if (!g.cancel(draft1, 220).previewing()) throw new AssertionError("Old cancel won");
            hidden(g.confirm(draft2, 30200));
            if (!g.snapshot().previewTimedOut) throw new AssertionError("Draft deadline");
            Gate.Snapshot draft3 = g.preview(g.snapshot(), 30201);
            if (draft3.canConfirm || !g.confirm(draft3, 30202).previewing())
                throw new AssertionError("Immediate confirmation");
            g.previewDisplayed(draft1, 30202);
            if (g.tick(31202).canConfirm) throw new AssertionError("Stale observation");
            g.previewDisplayed(draft3, 31202);
            if (g.tick(32201).canConfirm) throw new AssertionError("Short review");
            g.previewDisplayed(draft3, 32201);
            Gate.Snapshot reviewed = g.tick(32202);
            if (!reviewed.canConfirm) throw new AssertionError("Review didn't arm");
            if (!g.confirm(draft3, 32202).previewing()) throw new AssertionError("Early button became valid");
            Gate.Snapshot live = g.confirm(reviewed, 32202);
            if (!live.viewerVisible() || live.previewing()) throw new AssertionError("View not shown");
            hidden(g.action(live, Gate.HOST, Gate.PAUSE, 32203));
            hidden(g.confirm(draft3, 32204));
            Gate.Snapshot draft4 = g.preview(g.snapshot(), 32205);
            expect(g.background(32206).state, 12);
            hidden(g.confirm(draft4, 32207));
            g.reset(draft4.generation);
            Gate.Snapshot replacement = verified(g, 32208);
            hidden(g.confirm(draft4, 32215));
            expect(g.action(draft4, Gate.HOST, Gate.END, 32216).state, 6);
            Gate.Snapshot pending = g.preview(replacement, 32217);
            expect(g.action(replacement, Gate.HOST, Gate.END, 32218).state, 8);
            hidden(g.confirm(pending, 32219));
        }
        try (Gate g = new Gate()) {
            Gate.Snapshot ready = verified(g, 0);
            Gate.Snapshot draft = g.preview(ready, 1800000);
            expect((int)draft.previewRemaining, 4);
            expect(g.confirm(draft, 1800004).state, 10);
            hidden(g.snapshot());
        }
        try (Gate g = new Gate()) {
            Gate.Snapshot draft = g.preview(verified(g, 0), 100);
            expect(g.confirm(draft, 99).state, 12);
            hidden(g.snapshot());
        }
        try (Gate g = new Gate()) {
            Gate.Snapshot draft = g.preview(verified(g, 0), 100);
            g.close();
            hidden(g.confirm(draft, 110));
        }
        System.out.println("ANDROID_DRAFT_CONSENT_OK");
    }
    private void rehearsal() {
        for (int role : new int[]{Gate.HOST, Gate.VIEWER}) {
            try (Gate g = new Gate()) {
                Gate.Snapshot initial = g.snapshot();
                Gate.Snapshot invited = g.practiceMismatch(initial, 1);
                expect(invited.state, 1);
                expect(g.practiceMismatch(initial, 2).state, 1);
                Gate.Snapshot requested = g.action(invited, Gate.VIEWER, Gate.JOIN, 3);
                if (requested.example != null) throw new AssertionError("Early example");
                Gate.Snapshot comparing = g.action(requested, Gate.HOST, Gate.ACCEPT, 4);
                if (comparing.example == null || !comparing.example.mismatch ||
                        comparing.example.sharer.equals(comparing.example.viewer))
                    throw new AssertionError("Expected a mismatch");
                int action = role == Gate.HOST ? Gate.HOST_OK : Gate.VIEWER_OK;
                expect(g.action(comparing, role, action, 5).state, 11);
                if (g.snapshot().example != null) throw new AssertionError("Stale example");
                hidden(g.preview(comparing, 6));
                g.reset(comparing.generation);
                Gate.Snapshot ready = verified(g, 10);
                if (ready.example != null) throw new AssertionError("Example survived check");
                Gate.Snapshot draft = g.preview(ready, 20);
                for (long time : new long[]{1020, 15020, 30019}) {
                    if (g.confirm(draft, time).viewerVisible() || g.snapshot().canConfirm)
                        throw new AssertionError("Timer alone permitted sharing");
                }
                hidden(g.previewDisplayed(draft, 30020));
            }
        }
        try (Gate g = new Gate()) {
            Gate.Snapshot ready = verified(g, 0);
            Gate.Snapshot draft = g.preview(ready, 100);
            g.previewDisplayed(draft, 150);
            Gate.Snapshot armed = g.tick(1150);
            if (!armed.canConfirm) throw new AssertionError("Review required");
            hidden(g.cancel(armed, 1200));
            Gate.Snapshot fresh = g.preview(g.snapshot(), 1300);
            g.previewDisplayed(armed, 1301);
            if (g.tick(2400).canConfirm || !g.confirm(armed, 2400).previewing())
                throw new AssertionError("Previous review carried forward");
            g.previewDisplayed(fresh, 2500);
            expect(g.background(3500).state, 12);
            hidden(g.confirm(fresh, 3501));
        }
        System.out.println("ANDROID_EXAMPLE_AND_REVIEW_OK");
    }
    private void run() {
        lifecycle();presenter();drafts();rehearsal();
        int state=0;
        state=expect(step(state,0,0),1);
        state=expect(step(state,1,1),2);
        expect(step(state,1,2),-1);
        state=expect(step(state,0,2),3);
        expect(step(state,0,5),-1);
        state=expect(step(state,1,4),5);
        state=expect(step(state,0,3),6);
        state=expect(step(state,0,5),7);
        state=expect(step(state,0,6),6);
        state=expect(step(state,1,7),8);
        expect(step(state,0,0),-1);
        expect(step(1,2,9),10);
        expect(step(2,0,8),9);
        expect(step(3,1,10),11);
        expect(step(7,2,11),12);
        expect(step(-1,0,0),-1);
        System.out.println("JNI_POLICY_OK");
    }
    public static void main(String[] args) {
        System.load(args[0]);new SessionChecks().run();
    }
}
