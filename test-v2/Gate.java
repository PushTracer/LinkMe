package com.linkme.attended;

/** Offline JVM smoke test of the exact JNI symbol used by the preview.
 * No Android framework, device, network or user data is involved.
 */
public final class Gate {
    public native int step(int state, int actor, int event);
    private int expect(int actual, int expected) {
        if (actual != expected) throw new AssertionError("Expected " + expected + ", got " + actual);
        return actual;
    }
    private void run() {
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
        System.load(args[0]);new Gate().run();
    }
}
