use std::thread::sleep;
use std::time::Duration;

#[cfg(windows)]
#[link(name = "kernel32")]
unsafe extern "system" {
    fn Beep(frequency: u32, duration: u32) -> i32;
}

pub struct PlayState {
    octave: i32,
    length: u32,
    tempo: u32,
    articulation: f64,
}

impl Default for PlayState {
    fn default() -> Self {
        Self {
            octave: 4,
            length: 4,
            tempo: 120,
            articulation: 7.0 / 8.0,
        }
    }
}

impl PlayState {
    pub fn play(&mut self, source: &str) -> Result<(), String> {
        let source = source.to_ascii_uppercase();

        let chars: Vec<char> = source.chars().collect();

        let mut i = 0;

        while i < chars.len() {
            let ch = chars[i];
            i += 1;

            match ch {
                ' ' | '\t' | '\r' | '\n' => {}

                'L' => {
                    self.length = read_number(&chars, &mut i)
                        .filter(|n| (1..=64).contains(n))
                        .ok_or("illegal function call")?;
                }

                'O' => {
                    self.octave = read_number(&chars, &mut i)
                        .filter(|n| *n <= 6)
                        .ok_or("illegal function call")? as i32;
                }

                'T' => {
                    self.tempo = read_number(&chars, &mut i)
                        .filter(|n| (32..=255).contains(n))
                        .ok_or("illegal function call")?;
                }

                '>' => {
                    self.octave = (self.octave + 1).min(6);
                }

                '<' => {
                    self.octave = (self.octave - 1).max(0);
                }

                'M' => {
                    let mode = chars.get(i).copied().ok_or("illegal function call")?;

                    i += 1;

                    match mode {
                        'N' => {
                            self.articulation = 7.0 / 8.0;
                        }
                        'L' => {
                            self.articulation = 1.0;
                        }
                        'S' => {
                            self.articulation = 3.0 / 4.0;
                        }

                        // 포그라운드 재생
                        'F' => {}

                        'B' => {
                            return Err("background PLAY not supported".into());
                        }

                        _ => {
                            return Err("illegal function call".into());
                        }
                    }
                }

                'P' => {
                    let length = read_number(&chars, &mut i)
                        .filter(|n| (1..=64).contains(n))
                        .ok_or("illegal function call")?;

                    let duration = self.duration(length, &chars, &mut i);

                    sleep(Duration::from_millis(duration));
                }

                'N' => {
                    let note = read_number(&chars, &mut i)
                        .filter(|n| *n <= 84)
                        .ok_or("illegal function call")?;

                    let duration = self.duration(self.length, &chars, &mut i);

                    if note == 0 {
                        sleep(Duration::from_millis(duration));
                    } else {
                        self.play_note((note as i32) - 1, duration)?;
                    }
                }

                'A'..='G' => {
                    let mut note = match ch {
                        'C' => 0,
                        'D' => 2,
                        'E' => 4,
                        'F' => 5,
                        'G' => 7,
                        'A' => 9,
                        'B' => 11,
                        _ => unreachable!(),
                    };

                    // 샤프 / 플랫
                    match chars.get(i).copied() {
                        Some('#' | '+') => {
                            note += 1;
                            i += 1;
                        }

                        Some('-') => {
                            note -= 1;
                            i += 1;
                        }

                        _ => {}
                    }

                    let length = read_number(&chars, &mut i).unwrap_or(self.length);

                    if !(1..=64).contains(&length) {
                        return Err("illegal function call".into());
                    }

                    let duration = self.duration(length, &chars, &mut i);

                    let note = self.octave * 12 + note;

                    self.play_note(note, duration)?;
                }

                _ => {
                    return Err(format!("invalid PLAY command: {ch}"));
                }
            }
        }

        Ok(())
    }

    fn duration(&self, length: u32, chars: &[char], i: &mut usize) -> u64 {
        let mut ms = 240_000.0 / (self.tempo as f64) / (length as f64);

        // 점음표
        while chars.get(*i) == Some(&'.') {
            ms *= 1.5;
            *i += 1;
        }

        ms.round() as u64
    }

    fn play_note(&self, note: i32, duration: u64) -> Result<(), String> {
        if !(0..84).contains(&note) {
            return Err("illegal function call".into());
        }

        // GW-BASIC O3 C = Middle C
        let midi = 24 + note;

        let frequency = (440.0 * (2.0_f64).powf(((midi as f64) - 69.0) / 12.0)).round() as u32;

        let sound_time = ((duration as f64) * self.articulation).round() as u64;

        let rest_time = duration.saturating_sub(sound_time);

        play_tone(frequency, sound_time)?;

        if rest_time > 0 {
            sleep(Duration::from_millis(rest_time));
        }

        Ok(())
    }
}

fn read_number(chars: &[char], i: &mut usize) -> Option<u32> {
    let start = *i;

    let mut value = 0u32;

    while let Some(ch) = chars.get(*i) {
        let Some(digit) = ch.to_digit(10) else {
            break;
        };

        value = value.saturating_mul(10).saturating_add(digit);

        *i += 1;
    }

    if *i == start {
        None
    } else {
        Some(value)
    }
}

pub fn play_tone(frequency: u32, duration: u64) -> Result<(), String> {
    if duration == 0 {
        return Ok(());
    }

    #[cfg(windows)]
    {
        let success = unsafe { Beep(frequency, duration as u32) };

        if success == 0 {
            return Err("device i/o error".into());
        }
    }

    #[cfg(not(windows))]
    {
        let _ = frequency;

        sleep(Duration::from_millis(duration));
    }

    Ok(())
}
