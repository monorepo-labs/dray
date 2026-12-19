/// Room noise on a laptop mic peaks around here; at or below it reads as silence.
const FLOOR_DB = -50;

/// Ordinary speech into a Mac's built-in mic peaks around here; at or above it reads full.
const FULL_DB = -15;

/// The microphone's peak, 0–1 linear, as 0–1 on a decibel scale.
///
/// The peak is linear amplitude, and speech into a Mac's built-in mic peaks at
/// 0.02–0.2 with no gain applied, so drawn linearly a voice barely moved the
/// beam while a loud test file pinned it (#2365). Loudness is heard in
/// decibels, so mapping those makes a quiet voice and a loud one both swing it.
export function voiceLevel(peak: number): number {
  if (!(peak > 0)) return 0;
  const db = 20 * Math.log10(peak);
  return Math.min(1, Math.max(0, (db - FLOOR_DB) / (FULL_DB - FLOOR_DB)));
}
