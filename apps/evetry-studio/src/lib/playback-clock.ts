export interface LivePlaybackState {
  time: number;
  isPlaying: boolean;
  isBuffering: boolean;
  cachedRanges: [number, number][];
  diskCachedRanges: [number, number][];
}

type Listener = (state: LivePlaybackState) => void;

let current: LivePlaybackState = {
  time: 0,
  isPlaying: false,
  isBuffering: false,
  cachedRanges: [],
  diskCachedRanges: [],
};

const listeners = new Set<Listener>();

/**
 * Lightweight 60Hz playback store decoupled from App.tsx root React state.
 * Playhead needles, timecode badges, buffering pills, and the AE-style RAM cache
 * green bar subscribe here directly so playback triggers 0 full-app React re-renders.
 */
export const playbackClockStore = {
  get(): LivePlaybackState {
    return current;
  },

  update(patch: Partial<LivePlaybackState>): void {
    current = {
      time: patch.time !== undefined ? patch.time : current.time,
      isPlaying: patch.isPlaying !== undefined ? patch.isPlaying : current.isPlaying,
      isBuffering: patch.isBuffering !== undefined ? patch.isBuffering : current.isBuffering,
      cachedRanges: patch.cachedRanges !== undefined ? patch.cachedRanges : current.cachedRanges,
      diskCachedRanges:
        patch.diskCachedRanges !== undefined ? patch.diskCachedRanges : current.diskCachedRanges,
    };
    for (const cb of listeners) {
      try {
        cb(current);
      } catch {
        // Ignore subscriber errors
      }
    }
  },

  subscribe(cb: Listener): () => void {
    listeners.add(cb);
    return () => {
      listeners.delete(cb);
    };
  },
};
