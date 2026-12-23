let audio: AudioContext | null = null;

/** Short terminal beep. A machine without audio output stays silent. */
export function beep(): void {
  try {
    audio ??= new AudioContext();
    void audio.resume().catch(() => {});
    const oscillator = audio.createOscillator();
    const gain = audio.createGain();
    const end = audio.currentTime + 0.12;
    oscillator.frequency.value = 800;
    gain.gain.setValueAtTime(0.08, audio.currentTime);
    gain.gain.linearRampToValueAtTime(0, end);
    oscillator.connect(gain).connect(audio.destination);
    oscillator.start();
    oscillator.stop(end);
  } catch {
    audio = null;
  }
}
