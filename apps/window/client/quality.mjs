/** Rendered video only. No ICE, network addresses, SDP, screen pixels or persistent history. */
const valid = n => Number.isFinite(n) && n >= 0;
export class FrameWindow {
  constructor(startMs) {
    if (!valid(startMs)) throw new RangeError('bad-start');
    this.start=startMs;
    this.last=startMs;
    this.lastFrame=null;
    this.first=null;
    this.count=0;
    this.baseline=0;
    this.sampleAt=startMs;
    this.rate=null;
  }
  record(at) {
    if (!valid(at) || at < this.last) return false;
    this.last=at;
    if (this.first===null) this.first=Math.round(at-this.start);
    this.lastFrame=at;
    this.count++;
    return true;
  }
  sample(at) {
    if (!valid(at) || at < this.last) return null;
    this.last=at;
    const span=at-this.sampleAt;
    if (span>=1000) {
      // Backgrounded tabs can be throttled. Don't report an arbitrarily long
      // unobserved period as poor video throughput.
      this.rate=(span>3500 || this.first===null)?null:Math.round((this.count-this.baseline)*10000/span)/10;
      this.baseline=this.count;
      this.sampleAt=at;
    }
    // This is an observation about this player, never an ICE diagnosis.
    const state=this.lastFrame===null
      ? (at-this.start<4000?'waiting':'missing')
      : (at-this.lastFrame<4000?'playing':'quiet');
    return {firstMs:this.first,observed:this.count,fps:this.rate,state};
  }
}

/** A receiver allocates a fresh observer for each explicitly started media epoch. */
export function watchVideo(video, now=()=>performance.now()) {
  if (typeof video.requestVideoFrameCallback!=='function' ||
      typeof video.cancelVideoFrameCallback!=='function') return null;
  const source=video.srcObject;
  if (!source) return null;
  let frames=new FrameWindow(now()), token;
  function close() {
    if (!frames) return;
    frames=null;
    if (token!=null) video.cancelVideoFrameCallback(token);
  }
  function frame() {
    if (!frames || source!==video.srcObject) { close(); return; }
    if (!frames.record(now())) { close(); return; }
    token=video.requestVideoFrameCallback(frame);
  }
  token=video.requestVideoFrameCallback(frame);
  return {
    close,
    sample() {
      if (video.srcObject!==source) close();
      return frames?.sample(now()) ?? null;
    }
  };
}
