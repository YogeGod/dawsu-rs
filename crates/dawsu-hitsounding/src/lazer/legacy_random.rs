// Ported from osu!lazer (ppy/osu) at 131fe72a15581049401a588a13684938d4d0e0c7:
//   osu.Game/Utils/LegacyRandom.cs (NextUInt, Next, NextDouble)
// Copyright (c) ppy Pty Ltd <contact@ppy.sh>. Licensed under the MIT Licence (ADR 0027).

/// osu!'s own random numbers: the same seed gives the same map on every computer.
pub struct LegacyRandom {
    x: u32,
    y: u32,
    z: u32,
    w: u32,
}

impl LegacyRandom {
    pub fn new(seed: i32) -> LegacyRandom {
        LegacyRandom { x: seed as u32, y: 842_502_087, z: 3_579_807_591, w: 273_326_509 }
    }

    /// `Next()`: 0 up to `i32::MAX`.
    pub fn next_int(&mut self) -> i32 {
        let t = self.x ^ (self.x << 11);
        self.x = self.y;
        self.y = self.z;
        self.z = self.w;
        self.w = self.w ^ (self.w >> 19) ^ t ^ (t >> 8);
        (self.w & 0x7FFF_FFFF) as i32
    }

    /// `NextDouble()`: 0 up to 1.
    pub fn next_double(&mut self) -> f64 {
        f64::from(self.next_int()) / (f64::from(i32::MAX) + 1.0)
    }

    /// `Next(lowerBound, upperBound)`.
    pub fn next_between(&mut self, lower: i32, upper: i32) -> i32 {
        (f64::from(lower) + self.next_double() * f64::from(upper - lower)) as i32
    }
}
