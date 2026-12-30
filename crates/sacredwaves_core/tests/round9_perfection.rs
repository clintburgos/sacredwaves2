//! Black-box Round 9 acceptance and regression tests covering native ADTS decoding, CLI symmetry and dBFS readouts, core docs and presets, and final Web UI contracts.

#![warn(unused_variables, unused_assignments)]

use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use sacredwaves_core::audio_io::{decode_audio_bytes_native, load_audio, load_audio_bytes};
use sacredwaves_core::presets::{builtin_presets, find_preset};
use sacredwaves_core::types::SculptError;
use sacredwaves_core::SculptParams;

/// Minimal 9-frame (9216 samples at 44.1 kHz stereo) valid non-silent MPEG-2 AAC-LC ADTS fixture.
const TINY_ADTS_AAC: &[u8] = &[
    0xff, 0xf9, 0x50, 0xa0, 0x01, 0xa0, 0x00, 0x21, 0x00, 0x03, 0x40, 0x68, 0x1c, 0xff, 0xf9, 0x50,
    0xa0, 0x2d, 0x00, 0x00, 0x21, 0x0c, 0x0f, 0x93, 0xff, 0xff, 0xff, 0xff, 0xfc, 0x15, 0xbe, 0x08,
    0x84, 0x0c, 0xbf, 0xc7, 0xaf, 0xad, 0xdf, 0xb6, 0x46, 0x7b, 0xa8, 0x18, 0x17, 0x2a, 0xef, 0x4d,
    0x4f, 0x21, 0xef, 0x01, 0x12, 0x54, 0x92, 0x76, 0xb9, 0x31, 0x2f, 0x4b, 0xff, 0x12, 0x42, 0x3f,
    0xd2, 0x5b, 0xf2, 0x70, 0x4f, 0xfa, 0x4e, 0x7f, 0x91, 0xc0, 0x9f, 0xf9, 0x92, 0x7f, 0xc2, 0x92,
    0x4b, 0xfd, 0x34, 0xbf, 0xc8, 0x30, 0x87, 0xf8, 0x37, 0xff, 0x86, 0x61, 0x3f, 0xc3, 0xd7, 0xf2,
    0x84, 0x27, 0xfd, 0x79, 0x7f, 0xb5, 0xd9, 0x3f, 0xed, 0xab, 0xf7, 0xac, 0x87, 0xf1, 0xe7, 0xfe,
    0x80, 0x24, 0x7f, 0xb1, 0xbf, 0xf1, 0x61, 0x27, 0xfe, 0x59, 0x6f, 0xee, 0x12, 0x43, 0xed, 0x67,
    0xe0, 0x60, 0x8b, 0xf8, 0x79, 0x0f, 0xa1, 0x3f, 0x29, 0x49, 0xfc, 0x7e, 0xfc, 0x0f, 0x12, 0xf9,
    0x51, 0xf8, 0xf2, 0x21, 0xf7, 0x7b, 0x88, 0x12, 0xc7, 0x77, 0xb2, 0x3a, 0x6f, 0x48, 0x13, 0xf6,
    0xde, 0xc0, 0x87, 0x9c, 0x7c, 0xca, 0x45, 0x76, 0xaa, 0x78, 0x84, 0xe6, 0x5e, 0xc1, 0xb1, 0x36,
    0x63, 0x73, 0xb8, 0xaa, 0xe9, 0x8f, 0x04, 0x07, 0x4e, 0xff, 0x2d, 0x5b, 0x4b, 0x6a, 0x1e, 0xc3,
    0x9b, 0x01, 0xb8, 0xfc, 0xf8, 0xda, 0xc0, 0xa7, 0x57, 0xa4, 0xb5, 0xaf, 0x46, 0x76, 0x66, 0x38,
    0x0b, 0xa8, 0x96, 0xfc, 0x1d, 0xff, 0x1c, 0x4b, 0xf9, 0xc3, 0xc1, 0x99, 0xd2, 0xb6, 0x64, 0xa9,
    0x30, 0x89, 0xb6, 0xb1, 0x10, 0x61, 0xc7, 0xd7, 0xeb, 0xaf, 0x83, 0xf8, 0x9f, 0x7f, 0xce, 0xe7,
    0x72, 0x68, 0x2e, 0x56, 0x5c, 0x9a, 0x64, 0x01, 0xfe, 0x02, 0x24, 0x50, 0xb9, 0x39, 0x18, 0x09,
    0x49, 0x68, 0x62, 0xe7, 0x5e, 0x84, 0x4b, 0xc8, 0x7e, 0x2d, 0x21, 0xf4, 0xc7, 0xe8, 0x81, 0x3f,
    0xe9, 0xd7, 0xfd, 0xda, 0xc9, 0x7e, 0x95, 0xbe, 0x23, 0x93, 0xf1, 0xdf, 0xe1, 0x08, 0x87, 0xe0,
    0x1b, 0xfb, 0x46, 0x10, 0xfd, 0x25, 0xfa, 0x94, 0x87, 0xf5, 0x98, 0xfe, 0xa2, 0x64, 0x3f, 0x70,
    0x9f, 0xe1, 0xe8, 0x21, 0xfe, 0x76, 0xcf, 0xf2, 0xd2, 0x10, 0xfe, 0xf5, 0xbf, 0x7e, 0x49, 0xfe,
    0x52, 0xff, 0x15, 0x24, 0x7d, 0x19, 0xf5, 0x74, 0x9f, 0xc6, 0x7e, 0xa8, 0x4d, 0x2a, 0x20, 0x0a,
    0xe4, 0x30, 0x70, 0x89, 0xce, 0xc0, 0x12, 0x09, 0xea, 0x50, 0xce, 0x85, 0xba, 0x4d, 0xd7, 0x74,
    0xc2, 0x28, 0xd3, 0xcb, 0x78, 0xad, 0xc8, 0xa2, 0x84, 0xd5, 0x4e, 0xf4, 0x4a, 0xda, 0x41, 0xf3,
    0x5d, 0x9a, 0x9a, 0x49, 0xb8, 0xff, 0xf9, 0x50, 0xa0, 0x17, 0x60, 0x00, 0x21, 0x0c, 0x0f, 0x90,
    0x33, 0xff, 0xff, 0xff, 0xfc, 0xa5, 0x9e, 0x0a, 0xc7, 0x43, 0x05, 0xde, 0xb1, 0x9e, 0xd7, 0x73,
    0xcf, 0x1a, 0x3d, 0xac, 0xbd, 0xf4, 0x61, 0x72, 0xaa, 0x05, 0x10, 0xe1, 0x0f, 0x1f, 0x3a, 0xb3,
    0xea, 0x0c, 0xf5, 0x51, 0xe3, 0x89, 0x62, 0xd3, 0xa3, 0xe3, 0x4b, 0xff, 0xf0, 0x48, 0x72, 0xa7,
    0xd8, 0xa8, 0xd8, 0xdc, 0xfa, 0xcc, 0x5a, 0xa5, 0xc9, 0xad, 0xf6, 0x82, 0xde, 0x6f, 0xb4, 0x4c,
    0x7d, 0x6f, 0x81, 0x38, 0xd2, 0x84, 0x38, 0xe3, 0x76, 0xaf, 0x06, 0xb7, 0x56, 0x20, 0x52, 0x31,
    0xa4, 0x81, 0x7c, 0xf2, 0x42, 0xd1, 0x24, 0x09, 0x5f, 0x44, 0xc1, 0xd9, 0x8c, 0xd9, 0x26, 0x39,
    0x59, 0xaa, 0xc7, 0xab, 0x2f, 0x05, 0xda, 0xee, 0xb5, 0xae, 0x7c, 0x49, 0x65, 0x61, 0xa2, 0x80,
    0x42, 0x10, 0xb8, 0xaf, 0x26, 0x33, 0x5f, 0xbb, 0xf0, 0xe6, 0x7e, 0x31, 0xa5, 0x2e, 0x55, 0x40,
    0x84, 0x1a, 0x21, 0xe3, 0xe1, 0x49, 0x09, 0x29, 0xab, 0x86, 0x91, 0xb8, 0xe4, 0x32, 0x21, 0xbd,
    0x88, 0x4d, 0x5c, 0x58, 0x00, 0x7c, 0xc4, 0x98, 0x35, 0x0a, 0x54, 0x54, 0xd1, 0x58, 0x95, 0xd2,
    0x9d, 0xda, 0x82, 0xd5, 0x55, 0x9c, 0x99, 0xc7, 0x01, 0x43, 0xea, 0xdb, 0x13, 0x91, 0x67, 0xe0,
    0xff, 0xf9, 0x50, 0xa0, 0x0e, 0xa0, 0x00, 0x21, 0x0c, 0x0f, 0x90, 0x00, 0x7f, 0xff, 0xff, 0xfc,
    0xbd, 0x98, 0x94, 0xc5, 0x11, 0x06, 0x4f, 0xf8, 0xfa, 0xe3, 0xb7, 0x9b, 0xd6, 0xb8, 0xfc, 0x6b,
    0x53, 0xe9, 0x58, 0x17, 0x29, 0x20, 0x51, 0xe3, 0x0b, 0x9a, 0x8d, 0x9d, 0x81, 0xff, 0x58, 0x22,
    0x8b, 0x28, 0xee, 0xb4, 0x8b, 0x8f, 0x54, 0xd1, 0xfa, 0xea, 0x9e, 0x79, 0xe7, 0x9e, 0x79, 0xe7,
    0x9e, 0x7e, 0x69, 0xe7, 0x9f, 0x75, 0xfd, 0xb4, 0xd7, 0xaf, 0x09, 0x8b, 0x17, 0x37, 0xbe, 0xda,
    0x6a, 0x12, 0x64, 0x37, 0x32, 0x00, 0x3d, 0xeb, 0xde, 0x86, 0x9a, 0x00, 0x22, 0x0e, 0xc4, 0x0b,
    0x10, 0x86, 0xd6, 0xf5, 0x9f, 0xff, 0x22, 0xe5, 0x34, 0x08, 0x1c, 0x02, 0xbc, 0x18, 0x3e, 0x27,
    0x59, 0x3d, 0x5c, 0xa8, 0x1c, 0xff, 0xf9, 0x50, 0xa0, 0x10, 0x00, 0x00, 0x21, 0x0c, 0x0f, 0x90,
    0x40, 0xff, 0xff, 0xff, 0xfc, 0xc5, 0x99, 0x1e, 0x43, 0x02, 0x08, 0x42, 0x67, 0xce, 0xc7, 0x5c,
    0x6b, 0x5a, 0xfc, 0x6b, 0xae, 0x09, 0x06, 0x6d, 0x72, 0xaa, 0x06, 0x1f, 0x00, 0x00, 0x0f, 0x34,
    0xb5, 0x46, 0x3d, 0x25, 0x5a, 0xc7, 0xb1, 0x2c, 0x2c, 0x8c, 0x97, 0xa9, 0xac, 0x77, 0x38, 0x81,
    0x81, 0x81, 0x81, 0x81, 0x81, 0x81, 0x81, 0x81, 0x81, 0x81, 0xab, 0x83, 0x03, 0x7e, 0xac, 0x0d,
    0xa9, 0xb4, 0x30, 0x30, 0x32, 0x23, 0x60, 0xd5, 0xfc, 0x32, 0x46, 0xd9, 0x67, 0xc3, 0x7e, 0x78,
    0xa7, 0x25, 0x1d, 0x00, 0x02, 0xec, 0x15, 0x14, 0x00, 0x44, 0x1d, 0x88, 0x12, 0x23, 0x0d, 0x8d,
    0xef, 0xff, 0xe1, 0xe4, 0xb9, 0x47, 0x03, 0x08, 0x18, 0x19, 0x0e, 0xad, 0x21, 0x08, 0x4a, 0xa3,
    0x20, 0xe4, 0xac, 0x5f, 0x1e, 0xff, 0xf9, 0x50, 0xa0, 0x0d, 0xc0, 0x00, 0x21, 0x0c, 0x0f, 0x80,
    0x20, 0xff, 0xff, 0xff, 0xfc, 0xb5, 0x99, 0x16, 0xc2, 0x21, 0x06, 0xde, 0xfd, 0xef, 0x47, 0x1a,
    0xd7, 0x1a, 0x9f, 0xcd, 0xe9, 0xe4, 0xc5, 0xca, 0x48, 0x14, 0x38, 0xb2, 0xe2, 0x3a, 0xda, 0xc5,
    0x68, 0x4a, 0xef, 0x05, 0xa4, 0xee, 0xfb, 0x1a, 0x2b, 0xff, 0x61, 0x96, 0x59, 0x65, 0x96, 0x59,
    0x5d, 0xcc, 0xa3, 0x96, 0x59, 0x65, 0x96, 0x5a, 0x98, 0x78, 0x8a, 0x49, 0x40, 0xa3, 0xc6, 0x58,
    0x9f, 0x42, 0x0a, 0x6c, 0x4d, 0x63, 0x04, 0x88, 0xc3, 0x65, 0x78, 0x96, 0xe7, 0x7f, 0xfe, 0xf7,
    0x4b, 0x94, 0xd0, 0x27, 0xf0, 0x08, 0x35, 0x7f, 0x64, 0x0d, 0xfe, 0x58, 0xce, 0xa8, 0x40, 0x6a,
    0x01, 0x03, 0x80, 0xff, 0xf9, 0x50, 0xa0, 0x12, 0xe0, 0x00, 0x21, 0x0c, 0x0f, 0x80, 0x00, 0xff,
    0xff, 0xff, 0xfc, 0xcd, 0x99, 0x8c, 0x42, 0x63, 0x89, 0x00, 0x62, 0x10, 0x99, 0xfa, 0x3a, 0x2f,
    0xa7, 0x1f, 0x8b, 0xd7, 0xc6, 0x79, 0x0a, 0x53, 0x6b, 0x95, 0x77, 0xa8, 0x00, 0x7f, 0x80, 0x87,
    0x8a, 0x3e, 0xd1, 0xa4, 0xe7, 0xc2, 0x4c, 0xb1, 0x55, 0x07, 0xc6, 0x49, 0xae, 0x21, 0x00, 0xf0,
    0x5a, 0x5d, 0x9d, 0x84, 0x00, 0xc8, 0xcb, 0xaf, 0x09, 0x9e, 0x81, 0x45, 0x1b, 0x34, 0xcf, 0x2a,
    0x0b, 0x0e, 0xcf, 0x6e, 0x5d, 0x27, 0x59, 0xc6, 0x69, 0x28, 0xaa, 0x8b, 0x27, 0x01, 0xa8, 0xc5,
    0x06, 0x15, 0x05, 0x13, 0x66, 0xcc, 0x86, 0xcf, 0xd8, 0x23, 0xfa, 0xd8, 0x88, 0x58, 0x50, 0x01,
    0x10, 0x76, 0x20, 0x48, 0x90, 0x04, 0x21, 0x03, 0x08, 0x42, 0x09, 0xb9, 0xeb, 0xff, 0xe4, 0x9a,
    0x56, 0x2e, 0x55, 0xc0, 0xa1, 0xe0, 0x1e, 0x02, 0x1e, 0x23, 0x53, 0xa2, 0x53, 0x75, 0x35, 0x67,
    0x92, 0xa7, 0x15, 0x8b, 0xb9, 0x0b, 0x04, 0x44, 0x43, 0x80, 0xff, 0xf9, 0x50, 0xa0, 0x1a, 0xa0,
    0x00, 0x21, 0x0c, 0x0f, 0x90, 0x03, 0xbf, 0xff, 0xff, 0xfc, 0xa5, 0x9e, 0x0a, 0x41, 0x84, 0x21,
    0x04, 0x61, 0x46, 0xff, 0x8d, 0x6d, 0xd4, 0x9f, 0x13, 0xe2, 0x7d, 0x71, 0xd2, 0x00, 0xc1, 0x72,
    0xa2, 0x05, 0x05, 0x00, 0x0f, 0x53, 0x7f, 0xbc, 0xa9, 0xc7, 0x76, 0x41, 0xfc, 0x16, 0xb3, 0xe2,
    0x13, 0x1c, 0x03, 0xf6, 0x71, 0xe8, 0xe3, 0x07, 0x3c, 0x08, 0xb3, 0x00, 0x73, 0x0b, 0x71, 0x11,
    0xef, 0x7e, 0x31, 0x48, 0xe3, 0x44, 0x46, 0x34, 0x68, 0xb9, 0xd3, 0x54, 0x57, 0x6b, 0xae, 0x9a,
    0xce, 0x37, 0xb3, 0xdd, 0x62, 0x98, 0xa9, 0xa5, 0x39, 0x9a, 0xaa, 0x99, 0xcc, 0xb9, 0x28, 0x52,
    0x70, 0x69, 0x23, 0x75, 0x85, 0x46, 0x92, 0xc2, 0x5f, 0xda, 0xf3, 0x58, 0x03, 0x0f, 0x73, 0xd2,
    0x35, 0x38, 0xf4, 0xd7, 0x40, 0xec, 0xd1, 0x13, 0x15, 0x32, 0xf5, 0xd9, 0x55, 0xb6, 0x0c, 0xa6,
    0x02, 0x69, 0x91, 0x1d, 0x9c, 0x84, 0x03, 0x45, 0x85, 0x9e, 0x9b, 0xea, 0xea, 0x87, 0xc7, 0xfa,
    0x3e, 0xec, 0xb9, 0x02, 0xe5, 0x2c, 0x08, 0x0a, 0x4d, 0xa1, 0x8c, 0xdf, 0x87, 0xcd, 0x7a, 0x7f,
    0xd3, 0x39, 0x36, 0x04, 0xca, 0xdf, 0x42, 0x98, 0x56, 0x85, 0x9e, 0x75, 0x3c, 0xf3, 0x4c, 0xe1,
    0x1f, 0x96, 0xd4, 0xdd, 0xef, 0xe4, 0x5a, 0xbd, 0x79, 0xe6, 0xbd, 0x98, 0x62, 0xc5, 0xb1, 0x00,
    0x62, 0xc5, 0x99, 0x92, 0x69, 0xb1, 0x97, 0x29, 0xa6, 0x8b, 0x17, 0xc1, 0x6e, 0x4b, 0x80, 0xff,
    0xf9, 0x50, 0xa0, 0x0e, 0x00, 0x00, 0x21, 0x0c, 0x04, 0x4d, 0x30, 0x04, 0x42, 0x0f, 0x85, 0xe4,
    0x18, 0x33, 0xfd, 0x0b, 0x95, 0x70, 0xb8, 0x98, 0x78, 0x00, 0x07, 0x99, 0x25, 0xb6, 0x58, 0xef,
    0x17, 0x2c, 0x4e, 0x1b, 0x07, 0x39, 0x6b, 0xb4, 0xe5, 0x59, 0x1a, 0x93, 0xdc, 0x65, 0x5e, 0x96,
    0x3a, 0x45, 0xea, 0x0d, 0x81, 0x6e, 0x0a, 0x07, 0x77, 0x3b, 0xdc, 0xa1, 0xe9, 0x82, 0x40, 0xf8,
    0x4f, 0x0c, 0x93, 0x6e, 0x9c, 0x1f, 0xc9, 0x72, 0xb2, 0x06, 0x15, 0x0e, 0x00, 0x00, 0x0f, 0x70,
    0x5b, 0x2e, 0xf9, 0xc6, 0xe1, 0x2a, 0xd5, 0x9b, 0x14, 0x8b, 0xd5, 0x46, 0xa1, 0x5f, 0x9c, 0x56,
    0xb2, 0x5a, 0xda, 0x68, 0xd6, 0xcc, 0x53, 0x0b, 0x7c, 0x9c, 0x41, 0xc3, 0x5e, 0xbd, 0x6e,
];

struct TempDirGuard(PathBuf);

impl TempDirGuard {
    fn new(prefix: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "{prefix}_{}_{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn rewrite_adts_to_mpeg4(src: &[u8]) -> Vec<u8> {
    let mut out = src.to_vec();
    let mut pos = 0;
    while pos + 7 <= out.len() {
        assert_eq!(out[pos], 0xff);
        assert_eq!(out[pos + 1] & 0xf6, 0xf0);
        let frame_len = (((out[pos + 3] as usize) & 0x03) << 11)
            | ((out[pos + 4] as usize) << 3)
            | ((out[pos + 5] as usize) >> 5);
        assert!(frame_len >= 7 && pos + frame_len <= out.len());
        out[pos + 1] = 0xf1;
        pos += frame_len;
    }
    assert_eq!(pos, out.len());
    out
}

fn assert_unified_decode_err(err: SculptError, label: &str) {
    let msg = match err {
        SculptError::Decode(m) => m,
        other => panic!("{label}: expected SculptError::Decode, got {other:?}"),
    };
    assert!(
        !msg.contains("WAV/FLAC/AIFF/MP3/M4A/AAC/ALAC"),
        "{label}: legacy extension list leaked: {msg}"
    );
    assert_eq!(
        msg.matches(".wav").count(),
        1,
        "{label}: expected unified extension list (.wav once), got: {msg}"
    );
    assert_eq!(
        msg.matches(".opus").count(),
        1,
        "{label}: expected unified extension list (.opus once), got: {msg}"
    );
}

#[test]
fn audio_io_native_adts_mpeg2_mpeg4_id3_disk_and_garbage_errors() {
    let mpeg2_ref = decode_audio_bytes_native(TINY_ADTS_AAC, Some("aac"))
        .expect("MPEG-2 ADTS bytes must decode natively");
    assert_eq!(mpeg2_ref.sample_rate, 44_100);
    assert_eq!(mpeg2_ref.channels.len(), 2);
    assert!(mpeg2_ref.channels[0].len() >= 4096);
    assert!(mpeg2_ref.rms() > 1e-4);
    assert!(mpeg2_ref.channels.iter().flatten().all(|s| s.is_finite()));

    let no_hint = decode_audio_bytes_native(TINY_ADTS_AAC, None)
        .expect("ADTS syncword should decode natively even without hint_ext");
    assert_eq!(no_hint.channels[0].len(), mpeg2_ref.channels[0].len());
    assert!((no_hint.rms() - mpeg2_ref.rms()).abs() < 1e-9);

    let mpeg4_bytes = rewrite_adts_to_mpeg4(TINY_ADTS_AAC);
    let mpeg4 = decode_audio_bytes_native(&mpeg4_bytes, Some("aac"))
        .expect("MPEG-4 ADTS bytes must decode natively");
    assert_eq!(mpeg4.sample_rate, 44_100);
    assert_eq!(mpeg4.channels.len(), 2);
    assert_eq!(mpeg4.channels[0].len(), mpeg2_ref.channels[0].len());
    assert!((mpeg4.rms() - mpeg2_ref.rms()).abs() < 1e-9);

    let mut id3_prefixed = b"ID3\x03\x00\x00\x00\x00\x00\x04test".to_vec();
    id3_prefixed.extend_from_slice(TINY_ADTS_AAC);
    let id3_buf = decode_audio_bytes_native(&id3_prefixed, Some("aac"))
        .expect("ID3v2-prefixed ADTS must decode natively");
    assert_eq!(id3_buf.channels[0].len(), mpeg2_ref.channels[0].len());
    assert!((id3_buf.rms() - mpeg2_ref.rms()).abs() < 1e-9);

    let tmp = TempDirGuard::new("sacredwaves_r9_aac_disk");
    let aac_path = tmp.0.join("fixture.aac");
    fs::write(&aac_path, TINY_ADTS_AAC).unwrap();
    let disk = load_audio(&aac_path).expect("on-disk .aac file must decode natively");
    assert_eq!(disk.sample_rate, 44_100);
    assert_eq!(disk.channels.len(), 2);
    assert_eq!(disk.channels[0].len(), mpeg2_ref.channels[0].len());
    assert!((disk.rms() - mpeg2_ref.rms()).abs() < 1e-9);

    assert!(matches!(
        decode_audio_bytes_native(b"", Some("aac")),
        Err(SculptError::InvalidAudio(_))
    ));

    let garbage = b"not-an-adts-or-audio-payload";
    for ext in ["aac", "m4a"] {
        assert_unified_decode_err(
            decode_audio_bytes_native(garbage, Some(ext))
                .expect_err("garbage must fail native decode"),
            &format!("native {ext}"),
        );
        assert_unified_decode_err(
            load_audio_bytes(garbage, Some(ext)).expect_err("garbage must fail load_audio_bytes"),
            &format!("load_audio_bytes {ext}"),
        );
    }
}

#[test]
fn core_cargo_types_docs_symmetric_resolution_and_presets_round9_contracts() {
    let core_toml = include_str!("../Cargo.toml");
    for feat in ["\"caf\"", "\"ogg\"", "\"vorbis\""] {
        assert!(
            core_toml.contains(feat),
            "expected symphonia feature {feat} in sacredwaves_core/Cargo.toml"
        );
    }

    let types_rs = include_str!("../src/types.rs");
    for needle in [
        "resolved symmetrically relative to `base_sub_lock` by `SculptParams::effective_sub_lock()`",
        "resolved symmetrically relative to `base_dissonance` by `SculptParams::effective_dissonance_gravity()`",
    ] {
        assert!(
            types_rs.contains(needle),
            "expected symmetric mirror documentation in types.rs: {needle}"
        );
    }
    assert!(
        !types_rs.contains("sub_lock.max(sub_clean_strength)"),
        "stale .max() precedence claim must be removed from types.rs"
    );
    assert!(
        !types_rs.contains("takes precedence over legacy `macros.blend_clash` when non-zero"),
        "stale dissonance precedence claim must be removed from types.rs"
    );

    // Runtime symmetric baseline-diff resolution
    let p7 = SculptParams::from_preset("07_psycho_dissonance_sublock").unwrap();
    let mut sub_alias = p7.clone();
    sub_alias.macros.sub_lock = 0.0;
    assert_eq!(sub_alias.effective_sub_lock(), 0.0);
    let mut diss_alias = p7.clone();
    diss_alias.macros.blend_clash = -0.5;
    assert!((diss_alias.effective_dissonance_gravity() - (-0.5)).abs() < 1e-12);

    // Preset 13 gloss & preset numerical ordering note
    let p13 = find_preset("13_vhs_wobble_pad").expect("13_vhs_wobble_pad preset");
    assert!(
        p13.description.contains("warm worn-cassette saturation")
            && !p13.description.contains("even + odd harmonics"),
        "expected plain-English saturation gloss in 13_vhs_wobble_pad, got: {}",
        p13.description
    );

    let slugs: Vec<&str> = builtin_presets().iter().map(|p| p.slug).collect();
    let i05 = slugs.iter().position(|&s| s == "05_body_only").unwrap();
    let i06 = slugs.iter().position(|&s| s == "06_dust_only").unwrap();
    let i06b = slugs.iter().position(|&s| s == "06b_hits_only").unwrap();
    assert_eq!(i06, i05 + 1);
    assert_eq!(i06b, i06 + 1);

    let presets_rs = include_str!("../src/presets.rs");
    assert!(
        presets_rs.contains("Body -> Hits -> Dust"),
        "expected Body -> Hits -> Dust presentation note on builtin_presets()"
    );
}

#[test]
fn web_ui_round9_contracts() {
    let index_html = include_str!("../web/index.html");
    let style_css = include_str!("../web/style.css");
    let app_js = include_str!("../web/app.js");

    // 1. index.html contracts (P02, P06, P16, P17, P22, P23, P27)
    for tooltip in [
        r#"title="Stage 1: Blend tone shape, vibrato, drum hits, or dust from Donor onto Host""#,
        r#"title="Stage 2: Adjust pitch, time stretch, brightness tilt, and Body/Hits/Dust mix""#,
        r#"title="Stage 3: Lock sub-bass clean and shape chord smoothness vs. clash""#,
        r#"title="Stage 4: Add per-band compression, tape/tube warmth, glitch steps, and ducking""#,
        r#"title="Stage 5: Set master output volume and soft-ceiling headroom""#,
    ] {
        assert!(
            index_html.contains(tooltip),
            "expected plain musical breadcrumb tooltip in index.html: {tooltip}"
        );
    }

    assert!(index_html.contains(
        r#"<button type="button" id="last-seed-badge" class="seed-pin-btn" hidden title="Click to pin this Mutate seed into the Seed input"></button>"#
    ));
    assert!(index_html.contains(r#"aria-describedby="help-chimera-alignment""#));
    assert!(index_html.contains(
        r#"<p class="s-help" id="help-chimera-alignment">Loop repeats shorter Donor clips seamlessly; Stretch warps Donor duration to match Host; Trim cuts or pads Donor to Host length.</p>"#
    ));
    assert!(index_html.contains(
        r#"Keeps deep bass <span id="help-sub-cutoff-label">(&lt;100 Hz)</span> clean, steady, and solid"#
    ));
    assert!(index_html.contains(r#"<label for="s-clash_unified">Chord Smooth ↔ Clash</label>"#));
    assert!(index_html.contains(r#"(Dissonance Gravity · CLI: <span class="nowrap">--dissonance</span> / <span class="nowrap">--blend-clash</span> · JSON: psycho.dissonance_gravity)"#));
    assert!(index_html.contains(r#"<label for="s-warmth_asymmetry">Warmth Bias</label>"#));
    assert!(index_html.contains(
        r#"Dusty Lo-Fi ↔ Pure Tape ↔ Tube Bite: Center (0) gives smooth, balanced tape warmth. Sliding left (-1) tilts the wave for thick, dusty lo-fi warmth; sliding right (+1) tilts the opposite side for punchy, forward tube bite (adds rich asymmetric warmth either way<span class="cli-hint">; CLI: <span class="nowrap">--warmth-bias</span> · JSON: nonlinear.warmth_asymmetry</span>)."#
    ));
    assert!(!index_html.contains("odd-harmonic") && !index_html.contains("even-order"));
    assert!(index_html.contains("note and overtone pitches"));
    assert!(!index_html.contains("partial pitches"));

    // #shortcuts-modal defaults to Concept Guide tab first
    let tab_concepts_pos = index_html
        .find(r#"id="tab-concepts-btn""#)
        .expect("#tab-concepts-btn in index.html");
    let tab_shortcuts_pos = index_html
        .find(r#"id="tab-shortcuts-btn""#)
        .expect("#tab-shortcuts-btn in index.html");
    assert!(
        tab_concepts_pos < tab_shortcuts_pos,
        "#tab-concepts-btn must appear before #tab-shortcuts-btn"
    );
    assert!(index_html.contains(r#"id="tab-concepts-btn" class="seg-btn active""#));
    assert!(index_html.contains(r#"id="panel-concepts-tab" role="tabpanel""#));
    assert!(!index_html.contains(
        r#"id="panel-concepts-tab" role="tabpanel" aria-labelledby="tab-concepts-btn" hidden"#
    ));
    assert!(index_html.contains(
        r#"id="panel-shortcuts-tab" role="tabpanel" aria-labelledby="tab-shortcuts-btn" hidden"#
    ));
    assert!(index_html.contains("<code>--dissonance</code> / <code>--blend-clash</code>"));
    assert!(!index_html.contains("macros.blend_clash"));

    // 2. style.css contracts (P17, P22, P27, P30)
    assert!(style_css.contains(".seed-pin-btn"));
    assert!(style_css.contains(".seed-pin-btn[hidden] {\n  display: none;\n}"));
    let playhead_block_start = style_css
        .find(".playhead-wrap {")
        .expect(".playhead-wrap rule in style.css");
    let playhead_block_end = style_css[playhead_block_start..]
        .find('}')
        .expect("closing brace for .playhead-wrap");
    let playhead_block =
        &style_css[playhead_block_start..playhead_block_start + playhead_block_end];
    assert!(
        playhead_block.contains("min-width: 308px;")
            || playhead_block.contains("min-width: 310px;"),
        "expected desktop min-width >= 308px on .playhead-wrap, got:\n{playhead_block}"
    );
    let media_760 = style_css
        .find("@media (max-width: 760px)")
        .expect("@media (max-width: 760px)");
    assert!(
        style_css[media_760..]
            .contains(".playhead-wrap, #playhead-scrub {\n    min-width: 0;\n  }")
            || style_css[media_760..]
                .contains(".playhead-wrap,\n  #playhead-scrub {\n    min-width: 0;\n  }"),
        "expected 760px mobile reset on .playhead-wrap / #playhead-scrub"
    );
    assert!(
        style_css.contains(
            "input::placeholder,\ntextarea::placeholder {\n  color: #8fa3c2;\n  opacity: 1;\n}"
        ) || style_css.contains(
            "input::placeholder, textarea::placeholder {\n  color: #8fa3c2;\n  opacity: 1;\n}"
        ),
        "expected dark-theme placeholder contrast rule in style.css"
    );
    assert!(style_css.contains("#help-chimera-alignment"));
    assert!(
        style_css.contains("@media (max-width: 900px) and (min-width: 761px)")
            && style_css.contains(".sliders-list-2col .s-head"),
        "expected compact 2-col slider header breakpoint rules for 761px..=900px in style.css"
    );

    // 3. app.js contracts (P02, P03, P06, P07, P16, P17, P22, P24, P28, P30)
    assert!(
        app_js.contains(r#"helpSubCutoffLabel: document.getElementById("help-sub-cutoff-label")"#)
    );
    assert!(app_js.contains("els.helpSubCutoffLabel.textContent = `(<${hz} Hz)`"));

    assert!(app_js.contains("All sliders in target scope are locked — unlock sliders to Mutate"));
    assert!(app_js.contains("(click to pin)"));
    assert!(app_js.contains("Pinned Mutate seed"));
    assert!(app_js.contains("is Bypassed (un-bypass to hear changes)"));

    assert!(app_js.contains(r#"["05_body_only", "06b_hits_only", "06_dust_only"]"#));

    let sched_start = app_js
        .find("function scheduleAutoPreview(")
        .expect("scheduleAutoPreview in app.js");
    let sched_end = app_js[sched_start..]
        .find("\n  function ")
        .unwrap_or(app_js.len() - sched_start);
    let sched_fn = &app_js[sched_start..sched_start + sched_end];
    assert!(sched_fn.contains("if (state.previewAbort)"));
    assert!(sched_fn.contains("++state.activePreviewReqId"));
    assert!(sched_fn.contains("state.renderElapsedTimer"));
    assert!(sched_fn.contains("Render: Queued"));

    let render_start = app_js
        .find("async function renderPreview(")
        .expect("renderPreview in app.js");
    let render_end = app_js[render_start..]
        .find("\n  function ")
        .unwrap_or(app_js.len() - render_start);
    let render_fn = &app_js[render_start..render_start + render_end];
    let catch_idx = render_fn
        .find("} catch (err) {")
        .expect("catch in renderPreview");
    assert!(
        render_fn[catch_idx..].contains("if (reqId !== state.activePreviewReqId) return;"),
        "expected reqId guard in renderPreview() catch block"
    );

    assert!(app_js.contains(r#"window.matchMedia?.("(prefers-reduced-motion: reduce)")?.matches"#));
    assert!(app_js.contains(r#"behavior: reduceMotion ? "auto" : "smooth""#));
    assert!(app_js.contains(r#"switchHelpModalTab("concepts");"#));
    assert!(app_js.contains("els.tabConceptsBtn?.focus()"));
    assert!(app_js.contains("[els.tabConceptsBtn, els.tabShortcutsBtn]"));

    assert!(app_js.contains("activePresetSlug: state.activePresetSlug"));
    assert!(app_js.contains("activeRecipeSlug: state.activeRecipeSlug"));
    assert!(app_js.contains(r#""activePresetSlug" in obj"#));
    assert!(app_js.contains(r#""activeRecipeSlug" in obj"#));
    assert!(app_js.contains("refreshPresetModifiedBadges()"));

    let undo_start = app_js
        .find("async function undoBounce(")
        .expect("undoBounce in app.js");
    let undo_end = app_js[undo_start..]
        .find("\n  async function ")
        .or_else(|| app_js[undo_start..].find("\n  function "))
        .unwrap_or(app_js.len() - undo_start);
    let undo_fn = &app_js[undo_start..undo_start + undo_end];
    assert!(
        undo_fn.contains(r#"slot === "donor" && bounceRec?.wasSingleMode && !state.donor"#),
        "expected donor-scoped single-mode revert in undoBounce()"
    );

    let swap_start = app_js
        .find("async function swapSlots(")
        .expect("swapSlots in app.js");
    let swap_end = app_js[swap_start..]
        .find("\n  async function ")
        .or_else(|| app_js[swap_start..].find("\n  function "))
        .unwrap_or(app_js.len() - swap_start);
    let swap_fn = &app_js[swap_start..swap_start + swap_end];
    assert!(
        swap_fn.contains(r#"if (state.mode === "single" && state.donor)"#)
            && swap_fn.contains(r#"setMode("chimera")"#),
        "expected auto-expand to chimera on Swap A <-> B from single mode"
    );
}

#[test]
fn web_ui_and_core_round10_contracts() {
    let index_html = include_str!("../web/index.html");
    let style_css = include_str!("../web/style.css");
    let app_js = include_str!("../web/app.js");
    let readme_md = include_str!("../../../README.md");

    // 1. Preset 15 gloss (P02)
    let p15 = find_preset("15_mpc12_crunch").expect("15_mpc12_crunch preset");
    assert!(
        p15.description.contains("thick dusty drum-sampler grit")
            && !p15.description.contains("even + odd harmonics"),
        "expected plain-English grit gloss in 15_mpc12_crunch, got: {}",
        p15.description
    );

    // 2. README Windows How to Listen (P15)
    assert!(
        readme_md.contains("start first_sculpt.wav"),
        "expected Windows 'start first_sculpt.wav' in README.md How to Listen"
    );

    // 3. index.html Round 10 contracts (P01, P02, P04, P17, P22, P23)
    for needle in [
        "Natural-Phase (zero-AI, smudge-free)",
        r#"id="export-24-btn" class="btn btn-primary btn-compact""#,
        r#"id="pull-patch-btn" class="btn btn-ghost btn-compact" title="Pull latest patch pushed by an external Python or Max/MSP script">Sync Script Patch</button>"#,
        "Exact sound difference between Wet and Dry (-300 dB = identical) when Time Stretch is 1.00x",
        r#"Transfers Donor's natural pitch wobble and vibrato onto Host sustained tones (requires tonal content in both Host and Donor<span class="cli-hint">; CLI: <span class="nowrap">--drift</span> · JSON: chimera.drift_from_donor</span>)."#,
        "Sculpt Presets shape Stages 2–5 and preserve Stage 1 blend in Chimera mode",
        "Chimera Recipes load full Stage 1–5 cross-graft patches",
        "Additive Solo Body (Key: 1 — combine multiple [S] buttons, or click Body Only for 1-click exclusive solo)",
        "Additive Solo Hits (Key: 2 — combine multiple [S] buttons, or click Hits Only for 1-click exclusive solo)",
        "Additive Solo Dust (Key: 3 — combine multiple [S] buttons, or click Dust Only for 1-click exclusive solo)",
    ] {
        assert!(
            index_html.contains(needle),
            "expected Round 10 string in index.html: {needle}"
        );
    }
    assert!(
        !index_html.contains("residual null"),
        "stale 'residual null' tooltip should be removed from index.html"
    );

    // 4. style.css Round 10 contracts (P07, P27, P30)
    for needle in [
        "--muted-dim: #92a5c2;",
        ".slider-row.is-modified input[type=\"range\"]:disabled::-webkit-slider-thumb {\n  background: #b8c7dc;",
        ".slider-row.is-modified input[type=\"range\"]:disabled::-moz-range-thumb {\n  background: #b8c7dc;",
        ".chamber-panel.is-bypassed .slider-row:not(.is-bypass-exempt) .s-val {\n  color: var(--muted-dim);\n}",
        ".chamber-panel.is-bypassed .slider-row.is-modified:not(.is-bypass-exempt) .s-head label {\n  color: var(--muted-dim);\n}",
        ".chamber-panel.is-bypassed .slider-row.is-modified:not(.is-bypass-exempt) .s-val {\n  color: #e5c77b;\n  border-color: rgba(245, 158, 11, 0.38);\n}",
        ".chamber-panel.is-bypassed .slider-row:not(.is-bypass-exempt) input[type=\"range\"]::-webkit-slider-thumb {\n  background: #e2e8f0;",
        ".chamber-panel.is-bypassed .slider-row.is-modified:not(.is-bypass-exempt) input[type=\"range\"]::-webkit-slider-thumb {\n  background: #edd28a;\n  border: 2px solid #090c12;",
        ".chamber-panel.is-bypassed .slider-row:not(.is-bypass-exempt) input[type=\"range\"]::-moz-range-thumb {\n  background: #e2e8f0;",
        ".chamber-panel.is-bypassed .slider-row.is-modified:not(.is-bypass-exempt) input[type=\"range\"]::-moz-range-thumb {\n  background: #edd28a;\n  border: 2px solid #090c12;",
    ] {
        assert!(
            style_css.contains(needle),
            "expected Round 10 CSS rule in style.css: {needle}"
        );
    }
    let media_1400 = style_css
        .find("@media (max-width: 1400px)")
        .expect("@media (max-width: 1400px) in style.css");
    let media_next = style_css[media_1400 + 1..]
        .find("@media ")
        .map(|i| media_1400 + 1 + i)
        .unwrap_or(style_css.len());
    assert!(
        style_css[media_1400..media_next].contains("font-size: 11px;"),
        "expected .subtitle font-size: 11px inside @media (max-width: 1400px)"
    );

    // 5. app.js Round 10 contracts (P01..P07, P15..P26)
    // Snapshot state.mute & mode + stashedChimeraRecipeSlug save/restore
    let collect_start = app_js
        .find("function collectRawState(")
        .expect("collectRawState in app.js");
    let collect_end = app_js[collect_start..]
        .find("\n  function ")
        .unwrap_or(app_js.len() - collect_start);
    let collect_fn = &app_js[collect_start..collect_start + collect_end];
    assert!(collect_fn.contains("mode: state.mode"));
    assert!(collect_fn.contains("stashedChimeraRecipeSlug: state.stashedChimeraRecipeSlug"));

    let restore_start = app_js
        .find("function restoreFullSnapshotObj(")
        .expect("restoreFullSnapshotObj in app.js");
    let restore_end = app_js[restore_start..]
        .find("\n  function ")
        .unwrap_or(app_js.len() - restore_start);
    let restore_fn = &app_js[restore_start..restore_start + restore_end];
    assert!(
        restore_fn.contains("if (obj.mute) state.mute = { ...obj.mute };"),
        "expected fixed state.mute = {{ ...obj.mute }} in restoreFullSnapshotObj()"
    );
    assert!(
        !restore_fn.contains("if (obj.mute) state.mute = { ...state.mute };"),
        "stale state.mute self-copy bug must be absent"
    );
    let mode_idx = restore_fn
        .find(r#"setMode(obj.mode, { skipRecipeClear: true });"#)
        .expect("setMode(obj.mode, { skipRecipeClear: true }) in restoreFullSnapshotObj()");
    let preset_idx = restore_fn
        .find("state.activePresetSlug = obj.activePresetSlug;")
        .expect("activePresetSlug restore in restoreFullSnapshotObj()");
    let recipe_idx = restore_fn
        .find("state.activeRecipeSlug = obj.activeRecipeSlug;")
        .expect("activeRecipeSlug restore in restoreFullSnapshotObj()");
    assert!(
        mode_idx < preset_idx && mode_idx < recipe_idx,
        "setMode(obj.mode, {{ skipRecipeClear: true }}) must run BEFORE restoring activePresetSlug and activeRecipeSlug"
    );
    assert!(restore_fn
        .contains("state.stashedChimeraRecipeSlug = obj.stashedChimeraRecipeSlug ?? null;"));

    // Stale wetSource cleanup in renderPreview() during A: Dry playback & buffer check in setAbMode()
    let render_start = app_js
        .find("async function renderPreview(")
        .expect("renderPreview in app.js");
    let render_end = app_js[render_start..]
        .find("\n  function ")
        .unwrap_or(app_js.len() - render_start);
    let render_fn = &app_js[render_start..render_start + render_end];
    assert!(
        render_fn.contains(
            r#"if (state.abMode === "dry" && wasPlaying && state.playingRawSlot !== "instant")"#
        ) && render_fn.contains("state.wetSource.stop();")
            && render_fn.contains("state.wetSource.disconnect();")
            && render_fn.contains("state.wetSource = null;"),
        "expected stale wetSource stop/disconnect during A: Dry playback in renderPreview()"
    );

    let ab_start = app_js
        .find("function setAbMode(")
        .expect("setAbMode in app.js");
    let ab_end = app_js[ab_start..]
        .find("\n  function ")
        .unwrap_or(app_js.len() - ab_start);
    let ab_fn = &app_js[ab_start..ab_start + ab_end];
    assert!(
        ab_fn.contains("(!state.wetSource || state.wetSource.buffer !== state.wetAudioBuffer)")
            && ab_fn.contains("startWebAudioPlayback(getPlayheadSec())"),
        "expected wetSource.buffer !== state.wetAudioBuffer sync via getPlayheadSec() in setAbMode()"
    );

    // P01 throttle-free stem export, P04 32-bit Float label, P02 CLI flags/readouts, P05 gating, P15/P16/P17/P19/P22/P24/P26
    assert!(
        !app_js.contains("setTimeout(() => triggerBrowserDownload("),
        "exportThreeStems must not stagger multi-file triggerBrowserDownload calls"
    );
    let stems_zip_pos = index_html
        .find(r#"id="export-stems-zip-btn""#)
        .expect("#export-stems-zip-btn in index.html");
    let stems_disk_pos = index_html
        .find(r#"id="export-stems-btn""#)
        .expect("#export-stems-btn in index.html");
    assert!(
        stems_zip_pos < stems_disk_pos,
        "#export-stems-zip-btn must appear before #export-stems-btn in index.html"
    );
    assert!(
        index_html.contains("Save 3 Stems to Disk"),
        "#export-stems-btn must be labeled Save 3 Stems to Disk in index.html"
    );
    for needle in [
        r#"json.bit_depth === "32f" || json.bit_depth === 32"#,
        r#""32-bit Float""#,
        "`~${inOct.toFixed(1)} octaves · ${spreadTag(p.spectral_spread_erb)}`",
        "const spreadTitleBase = `${spreadTipPrefix} (${p.spectral_spread_erb.toFixed(2)} ERB)`;",
        "return `${stSign}${st.toFixed(decimals)} st (~${erbSign}${erbApprox.toFixed(2)} ear-bands)`;",
        "readout.title = `(${erbSign}${erbApprox.toFixed(2)} ERB ear-band shift) · Click to type exact value · Double-click / Alt+Click slider or press R to reset`;",
        r#"parts.push("--blend-clash""#,
        r#"parts.push("--grit""#,
        r#"parts.push("--body-fx""#,
        r#"parts.push("--hits-fx""#,
        r#"parts.push("--dust-fx""#,
        "Math.abs(getVal(\"s-clash_unified\")) > 1e-4",
        "getVal(\"s-roughness_boost\") > 1e-4",
        "sub_clean_cutoff_hz: !psychoCutoffUsed",
        r#"if (param === "sub_clean_cutoff_hz" || param === "duck_release_ms") tol = 0.04;"#,
        "Math.abs(n - Math.round(n)) > 0.04 ? n.toFixed(1) : Math.round(n)",
        r#"startInstantDemoStream("corner1_percussive", demoToken)"#,
        r#"slot === "host" ? "Slot A Host Demo Sounds" : "Slot B Donor Demo Sounds""#,
        r#"`Load ${f.label} into ${slot === "host" ? "Slot A (Host)" : "Slot B (Donor)"}`"#,
        "What Changed (Sculpted minus Original) requires Time Stretch = 1.00x (equal Wet and Dry lengths)",
        "state.stashedChimeraRecipeSlug = state.activeRecipeSlug;",
        "function updateLegendVisibility()",
        r#"els.legendDonor.hidden = isLayers || isDelta || state.mode !== "chimera";"#,
        r#"els.scalePeakBtn.textContent = isWave ? "Compare Envelope Shape" : "Compare Tone Shape";"#,
        "if (wasSoloPreset)",
    ] {
        assert!(
            app_js.contains(needle),
            "expected Round 10 contract in app.js: {needle}"
        );
    }
    assert!(
        !app_js.contains("32f-bit"),
        "app.js must never emit '32f-bit'"
    );
    let cutoff_used_start = app_js
        .find("const psychoCutoffUsed =")
        .expect("psychoCutoffUsed in app.js");
    let cutoff_used_end = app_js[cutoff_used_start..]
        .find(';')
        .expect("end of psychoCutoffUsed in app.js");
    let cutoff_used_expr = &app_js[cutoff_used_start..cutoff_used_start + cutoff_used_end];
    assert!(
        !cutoff_used_expr.contains("s-missing_fundamental"),
        "psychoCutoffUsed must NOT gate on s-missing_fundamental: {cutoff_used_expr}"
    );
}
