//! Black-box Round 8 acceptance and regression tests covering ADTS AAC decoding, presets, HTTP workbench telemetry and clamping warnings, Web UI contracts, and README quickstart docs.

#![warn(unused_variables, unused_assignments)]

use sacredwaves_core::audio_io::{decode_audio_bytes_native, load_audio_bytes};
use sacredwaves_core::presets::{builtin_presets, find_preset};
use sacredwaves_core::types::SculptError;

/// Minimal 9-frame (9216 samples at 44.1 kHz stereo) valid non-silent AAC-LC ADTS fixture.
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

#[test]
fn audio_io_adts_aac_decodes_natively_and_error_lists_single_unified_extensions() {
    for audio in [
        decode_audio_bytes_native(TINY_ADTS_AAC, Some("aac"))
            .expect("decode_audio_bytes_native must decode embedded ADTS AAC purely in Rust"),
        load_audio_bytes(TINY_ADTS_AAC, Some("aac"))
            .expect("embedded ADTS AAC fixture must decode natively without external tools"),
    ] {
        assert_eq!(audio.sample_rate, 44_100);
        assert_eq!(audio.channels.len(), 2);
        assert!(
            audio.channels[0].len() >= 4096,
            "expected >= 4096 decoded samples, got {}",
            audio.channels[0].len()
        );
        assert!(audio.rms() > 1e-4, "expected non-silent decoded AAC");
        assert!(audio.channels.iter().flatten().all(|s| s.is_finite()));
    }

    let err = load_audio_bytes(b"definitely-not-an-audio-stream", Some("m4a"))
        .expect_err("garbage bytes must fail decoding");
    let msg = match err {
        SculptError::Decode(m) => m,
        other => panic!("expected SculptError::Decode, got {other:?}"),
    };
    assert!(
        !msg.contains("WAV/FLAC/AIFF/MP3/M4A/AAC/ALAC"),
        "legacy mismatched extension list leaked into error: {msg}"
    );
    assert_eq!(
        msg.matches(".wav").count(),
        1,
        "expected single unified 11-extension list (.wav once) in: {msg}"
    );
    assert_eq!(
        msg.matches(".opus").count(),
        1,
        "expected single unified 11-extension list (.opus once) in: {msg}"
    );
}

#[test]
fn presets_round8_wording_ordering_and_chord_sublock_aliases() {
    let presets = builtin_presets();
    let slugs: Vec<&str> = presets.iter().map(|p| p.slug).collect();

    let idx_05 = slugs.iter().position(|&s| s == "05_body_only").unwrap();
    let idx_06 = slugs.iter().position(|&s| s == "06_dust_only").unwrap();
    let idx_06b = slugs.iter().position(|&s| s == "06b_hits_only").unwrap();
    let idx_07 = slugs
        .iter()
        .position(|&s| s == "07_psycho_dissonance_sublock")
        .unwrap();
    assert_eq!(idx_06, idx_05 + 1, "06_dust_only must follow 05_body_only");
    assert_eq!(
        idx_06b,
        idx_06 + 1,
        "06b_hits_only must follow 06_dust_only immediately: {slugs:?}"
    );
    assert_eq!(
        idx_07,
        idx_06b + 1,
        "07_psycho_dissonance_sublock must follow 06b_hits_only: {slugs:?}"
    );

    let p4 = find_preset("04_digital_fracture").expect("04_digital_fracture preset");
    assert!(
        p4.description.contains("Steps note and overtone pitches")
            && !p4.description.contains("Steps partial pitches"),
        "unexpected 04_digital_fracture description: {}",
        p4.description
    );

    let p7 = find_preset("07_psycho_dissonance_sublock").expect("07 preset");
    let alias_a = find_preset("chord_sublock").expect("chord_sublock alias");
    let alias_b = find_preset("07_chord_sublock").expect("07_chord_sublock alias");
    assert_eq!(alias_a.slug, p7.slug);
    assert_eq!(alias_b.slug, p7.slug);
    assert_eq!(alias_a.params, p7.params);
    assert_eq!(alias_b.params, p7.params);
}

#[test]
fn web_ui_and_readme_round8_contracts() {
    let index_html = include_str!("../web/index.html");
    let style_css = include_str!("../web/style.css");
    let app_js = include_str!("../web/app.js");
    let readme = include_str!("../../../README.md");

    // 1. CSS .sliders-list.sliders-list-2col specificity & 760px collapse (P27)
    let base_idx = style_css
        .find(".sliders-list {")
        .expect(".sliders-list rule in style.css");
    let two_col_idx = style_css
        .find(".sliders-list.sliders-list-2col {")
        .expect(".sliders-list.sliders-list-2col rule in style.css");
    assert!(
        two_col_idx > base_idx,
        ".sliders-list.sliders-list-2col must appear AFTER .sliders-list in style.css"
    );
    assert!(style_css.contains("@media (max-width: 760px)"));

    // 2. Unified telemetry thresholds & SHORT_PARAM_LABELS.clash_unified (P11, P23)
    assert!(app_js.contains(
        r#"const spreadTag = (v) => (v < 2.5 ? "Focused" : v < 6.0 ? "Balanced" : "Wide");"#
    ));
    assert!(app_js.contains(
        r#"const roughTag = (v) => (v < 0.05 ? "Smooth" : v < 0.15 ? "Mild" : v < 0.30 ? "Gritty" : "Harsh");"#
    ));
    assert!(app_js.contains(r#"clash_unified: "Chord""#));
    assert!(!app_js.contains(r#"clash_unified: "Clash""#));

    // 3. Fine 0.0004 tolerance, 3-decimal sub-cent formatting, Dry playback, clipping guard, exclusive active highlight (P02, P17, P18, P19, P21, P22)
    assert!(app_js.contains(r#"time_stretch: { type: "log", uiStep: 0.0005, anchor: 1.0 }"#));
    assert!(app_js.contains(r#"dispersion_stretch: { type: "log", uiStep: 0.0005, anchor: 1.0 }"#));
    assert!(app_js.contains("cleanZero(rawN, 0.0004)"));
    assert!(app_js.contains("hasSubCentPrecision"));
    assert!(app_js.contains(".toFixed(hasSubCentPrecision(v, d) ? 3 : 2)"));
    assert!(app_js.contains("Body+Hits"));
    assert!(app_js.contains("Safety Peak Limiter (Clean <0 dBFS)"));
    assert!(app_js.contains("dB trimmed"));
    assert!(app_js.contains("inputSubLrCorr"));
    assert!(app_js.contains("X-Input-Sub-Lr-Corr"));
    assert!(app_js.contains("(state.gainStripStale || !state.outputTelemetry)"));
    assert!(app_js.contains("state.activeRecipeSlug = null;"));
    assert!(app_js.contains("Pitch Shift clamped to"));

    // 4. HTML checkboxes .check-help, headers, diagnostics, and tooltips (P02)
    assert!(index_html
        .contains("Centers deep bass evenly in both speakers for tight club subs and headphones<span class=\"cli-hint\"> (CLI: <span class=\"nowrap\">--sub-mono</span> · JSON: psycho.sub_mono_fold)</span>."));
    assert!(index_html.contains(
        "Skips squeezing the Hits layer so drum attacks keep their crisp natural punch<span class=\"cli-hint\"> (CLI: <span class=\"nowrap\">--bypass-hits-squeeze</span> · JSON: nonlinear.preserve_transient_crest)</span>."
    ));
    assert!(
        index_html.contains("Turns off the safety peak limiter for raw floating-point headroom<span class=\"cli-hint\"> (CLI: <span class=\"nowrap\">--bypass-ceiling</span> · JSON: bypass_ceiling)</span>.")
    );
    assert!(index_html.contains("Lossless Rebuild Diff · Tracked Tones"));
    assert!(index_html.contains("Stage 2 · Pitch, Time &amp; 3-Layer Mix"));
    assert!(index_html.contains("Stage 4 · Squeeze, Warmth &amp; Lo-Fi Grit"));
    assert!(index_html.contains(
        "Gaplessly switch Dry (Original), Wet (Sculpted), or What Changed (subtracts Original from Sculpted so silence / &ldquo;null&rdquo; = zero change)"
    ));
    assert!(index_html.contains(
        r#"<dt><span id="m-sub-corr-label">Sub-Bass Stereo Match (&lt;100 Hz)</span> <span class="metric-hint">+1 mono · 0 wide</span></dt>"#
    ));
    assert!(!index_html.contains(r#"<dt id="m-sub-corr-label""#));

    // 5. README PowerShell persistent Path, user quickstart, and X-Clipped-Samples / clipped_samples (P15, P21)
    assert!(readme.contains(r#"[Environment]::SetEnvironmentVariable("Path""#));
    assert!(readme.contains("Bring your own audio file:"));
    assert!(readme.contains(
        "sacredwaves sculpt path/to/your_sound.wav --preset 09_dusty_lofi_cassette -o your_sound_lofi.wav"
    ));
    assert!(readme.contains("X-Clipped-Samples"));
    assert!(readme.contains("clipped_samples"));
}

#[cfg(feature = "workbench")]
mod workbench_round8_http_tests {
    use std::collections::BTreeMap;
    use std::f64::consts::TAU;
    use std::fs;
    use std::io::{Read, Write};
    use std::net::{SocketAddr, TcpStream};
    use std::path::{Path, PathBuf};
    use std::sync::mpsc;
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    use sacredwaves_core::audio_io::encode_wav_bytes;
    use sacredwaves_core::types::{AudioBuffer, ExportBitDepth};
    use sacredwaves_core::workbench_server::serve_workbench_with_hook;

    #[derive(Clone, Debug, PartialEq)]
    enum JsonVal {
        Null,
        Bool(bool),
        Num(f64),
        Str(String),
        Arr(Vec<JsonVal>),
        Obj(BTreeMap<String, JsonVal>),
    }

    impl JsonVal {
        fn as_str(&self) -> Option<&str> {
            match self {
                JsonVal::Str(s) => Some(s),
                _ => None,
            }
        }

        fn as_f64(&self) -> Option<f64> {
            match self {
                JsonVal::Num(n) => Some(*n),
                _ => None,
            }
        }

        fn as_arr(&self) -> Option<&[JsonVal]> {
            match self {
                JsonVal::Arr(a) => Some(a),
                _ => None,
            }
        }

        fn get(&self, key: &str) -> Option<&JsonVal> {
            match self {
                JsonVal::Obj(m) => m.get(key),
                _ => None,
            }
        }
    }

    struct MiniJson<'a> {
        bytes: &'a [u8],
        pos: usize,
    }

    impl<'a> MiniJson<'a> {
        fn parse(src: &'a str) -> Result<JsonVal, String> {
            let mut p = Self {
                bytes: src.as_bytes(),
                pos: 0,
            };
            let v = p.val()?;
            p.ws();
            if p.pos != p.bytes.len() {
                return Err(format!("trailing bytes at {}", p.pos));
            }
            Ok(v)
        }

        fn ws(&mut self) {
            while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_whitespace() {
                self.pos += 1;
            }
        }

        fn val(&mut self) -> Result<JsonVal, String> {
            self.ws();
            let b = *self.bytes.get(self.pos).ok_or("unexpected EOF")?;
            match b {
                b'n' => {
                    self.expect(b"null")?;
                    Ok(JsonVal::Null)
                }
                b't' => {
                    self.expect(b"true")?;
                    Ok(JsonVal::Bool(true))
                }
                b'f' => {
                    self.expect(b"false")?;
                    Ok(JsonVal::Bool(false))
                }
                b'"' => self.str_lit().map(JsonVal::Str),
                b'[' => self.arr(),
                b'{' => self.obj(),
                b'-' | b'0'..=b'9' => self.num(),
                _ => Err(format!("unexpected byte '{}' at {}", b as char, self.pos)),
            }
        }

        fn expect(&mut self, tok: &[u8]) -> Result<(), String> {
            if self.bytes[self.pos..].starts_with(tok) {
                self.pos += tok.len();
                Ok(())
            } else {
                Err(format!("expected token at {}", self.pos))
            }
        }

        fn str_lit(&mut self) -> Result<String, String> {
            self.pos += 1;
            let mut out = String::new();
            while self.pos < self.bytes.len() {
                let b = self.bytes[self.pos];
                self.pos += 1;
                if b == b'"' {
                    return Ok(out);
                }
                if b == b'\\' {
                    let esc = *self.bytes.get(self.pos).ok_or("unterminated escape")?;
                    self.pos += 1;
                    match esc {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\x08'),
                        b'f' => out.push('\x0c'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => {
                            let hex = std::str::from_utf8(
                                self.bytes
                                    .get(self.pos..self.pos + 4)
                                    .ok_or("bad unicode escape")?,
                            )
                            .map_err(|e| e.to_string())?;
                            self.pos += 4;
                            let code = u32::from_str_radix(hex, 16).map_err(|e| e.to_string())?;
                            out.push(char::from_u32(code).ok_or("invalid codepoint")?);
                        }
                        other => return Err(format!("unknown escape \\{}", other as char)),
                    }
                } else {
                    let start = self.pos - 1;
                    while self.pos < self.bytes.len()
                        && self.bytes[self.pos] >= 0x80
                        && (self.bytes[self.pos] & 0xC0) == 0x80
                    {
                        self.pos += 1;
                    }
                    let s = std::str::from_utf8(&self.bytes[start..self.pos])
                        .map_err(|e| e.to_string())?;
                    out.push_str(s);
                }
            }
            Err("unterminated string".to_string())
        }

        fn num(&mut self) -> Result<JsonVal, String> {
            let start = self.pos;
            if self.bytes.get(self.pos) == Some(&b'-') {
                self.pos += 1;
            }
            while self.bytes.get(self.pos).is_some_and(|b| {
                b.is_ascii_digit() || matches!(b, b'.' | b'e' | b'E' | b'+' | b'-')
            }) {
                if matches!(self.bytes[self.pos], b'+' | b'-')
                    && !matches!(self.bytes[self.pos - 1], b'e' | b'E')
                {
                    break;
                }
                self.pos += 1;
            }
            let s = std::str::from_utf8(&self.bytes[start..self.pos]).map_err(|e| e.to_string())?;
            let n = s.parse::<f64>().map_err(|e| e.to_string())?;
            Ok(JsonVal::Num(n))
        }

        fn arr(&mut self) -> Result<JsonVal, String> {
            self.pos += 1;
            let mut items = Vec::new();
            loop {
                self.ws();
                if self.bytes.get(self.pos) == Some(&b']') {
                    self.pos += 1;
                    return Ok(JsonVal::Arr(items));
                }
                items.push(self.val()?);
                self.ws();
                match self.bytes.get(self.pos) {
                    Some(&b',') => self.pos += 1,
                    Some(&b']') => {
                        self.pos += 1;
                        return Ok(JsonVal::Arr(items));
                    }
                    _ => return Err(format!("expected ',' or ']' at {}", self.pos)),
                }
            }
        }

        fn obj(&mut self) -> Result<JsonVal, String> {
            self.pos += 1;
            let mut map = BTreeMap::new();
            loop {
                self.ws();
                if self.bytes.get(self.pos) == Some(&b'}') {
                    self.pos += 1;
                    return Ok(JsonVal::Obj(map));
                }
                if self.bytes.get(self.pos) != Some(&b'"') {
                    return Err(format!("expected string key at {}", self.pos));
                }
                let k = self.str_lit()?;
                self.ws();
                if self.bytes.get(self.pos) != Some(&b':') {
                    return Err(format!("expected ':' at {}", self.pos));
                }
                self.pos += 1;
                let v = self.val()?;
                map.insert(k, v);
                self.ws();
                match self.bytes.get(self.pos) {
                    Some(&b',') => self.pos += 1,
                    Some(&b'}') => {
                        self.pos += 1;
                        return Ok(JsonVal::Obj(map));
                    }
                    _ => return Err(format!("expected ',' or '}}' at {}", self.pos)),
                }
            }
        }
    }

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

    fn start_server(exports_dir: &Path) -> SocketAddr {
        let (tx, rx) = mpsc::channel();
        let dir = exports_dir.to_path_buf();
        std::thread::spawn(move || {
            let _ = serve_workbench_with_hook(0, &dir, true, move |port| {
                let _ = tx.send(port);
            });
        });
        let port = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        format!("127.0.0.1:{port}").parse().unwrap()
    }

    fn http_raw(addr: SocketAddr, req: &[u8]) -> (String, Vec<u8>) {
        let mut client = TcpStream::connect(addr).unwrap();
        let _ = client.set_read_timeout(Some(Duration::from_secs(30)));
        client.write_all(req).unwrap();
        client.flush().unwrap();
        let mut raw = Vec::new();
        client.read_to_end(&mut raw).unwrap();
        let split = raw
            .windows(4)
            .position(|w| w == b"\r\n\r\n")
            .map(|i| i + 4)
            .unwrap();
        (
            String::from_utf8_lossy(&raw[..split]).to_string(),
            raw[split..].to_vec(),
        )
    }

    fn post_json(addr: SocketAddr, path: &str, body: &str) -> (String, Vec<u8>) {
        let req = format!(
            "POST {path} HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        );
        http_raw(addr, req.as_bytes())
    }

    fn get_req(addr: SocketAddr, path: &str) -> (String, Vec<u8>) {
        let req = format!("GET {path} HTTP/1.1\r\nHost: localhost\r\n\r\n");
        http_raw(addr, req.as_bytes())
    }

    fn header_val<'a>(headers: &'a str, name: &str) -> Option<&'a str> {
        let lower = name.to_ascii_lowercase();
        for line in headers.lines() {
            if let Some((k, v)) = line.split_once(':') {
                if k.trim().to_ascii_lowercase() == lower {
                    return Some(v.trim());
                }
            }
        }
        None
    }

    #[test]
    fn http_round8_missing_file_band_lr_dynamic_input_corr_and_clamping_warnings() {
        let tmp = TempDirGuard::new("sacredwaves_r8_http");
        let addr = start_server(&tmp.0);

        // 1. Missing file in POST /api/analyze emits explicit "Audio file not found: '...'"
        let missing_path = tmp.0.join("does_not_exist.wav");
        let missing_body = format!(
            r#"{{"path":"{}","slot":"host"}}"#,
            missing_path.to_string_lossy().replace('\\', "\\\\")
        );
        let (h_miss, b_miss) = post_json(addr, "/api/analyze", &missing_body);
        assert!(h_miss.starts_with("HTTP/1.1 400"));
        let j_miss = MiniJson::parse(std::str::from_utf8(&b_miss).unwrap()).unwrap();
        let miss_err = j_miss.get("error").and_then(JsonVal::as_str).unwrap();
        assert!(
            miss_err.contains("Audio file not found:")
                && miss_err.contains("does_not_exist.wav")
                && !miss_err.contains("Audio decode error"),
            "unexpected missing-file error: {miss_err}"
        );

        // 2. Analyze a stereo clip with in-phase 60 Hz sub and anti-phase 130 Hz upper-sub
        let sr = 44_100_u32;
        let len = (sr / 2) as usize;
        let mut left = Vec::with_capacity(len);
        let mut right = Vec::with_capacity(len);
        for i in 0..len {
            let t = i as f64 / sr as f64;
            let s60 = 0.25 * (TAU * 60.0 * t).sin();
            let s130 = 0.45 * (TAU * 130.0 * t).sin();
            let s500 = 0.20 * (TAU * 500.0 * t).sin();
            left.push(s60 + s130 + s500);
            right.push(s60 - s130 + s500);
        }
        let wav_path = tmp.0.join("sub_split.wav");
        let wav_bytes =
            encode_wav_bytes(&AudioBuffer::stereo(sr, left, right), ExportBitDepth::Pcm24).unwrap();
        fs::write(&wav_path, wav_bytes).unwrap();

        let ana_body = format!(
            r#"{{"path":"{}","slot":"host"}}"#,
            wav_path.to_string_lossy().replace('\\', "\\\\")
        );
        let (h_ana, b_ana) = post_json(addr, "/api/analyze", &ana_body);
        assert!(h_ana.starts_with("HTTP/1.1 200 OK"));
        let j_ana = MiniJson::parse(std::str::from_utf8(&b_ana).unwrap()).unwrap();

        for field in [
            "band_bandwidth_hz",
            "band_lr_correlation",
            "band_lr_energy_weights",
        ] {
            let arr = j_ana
                .get(field)
                .and_then(JsonVal::as_arr)
                .unwrap_or_else(|| panic!("missing {field} in POST /api/analyze"));
            assert_eq!(arr.len(), 48, "expected 48 bands for {field}");
            assert!(arr.iter().all(|v| v.as_f64().is_some_and(f64::is_finite)));
        }

        // Verify GET /api/slots also exposes all three band arrays
        let (h_slots, b_slots) = get_req(addr, "/api/slots");
        assert!(h_slots.starts_with("HTTP/1.1 200 OK"));
        let j_slots = MiniJson::parse(std::str::from_utf8(&b_slots).unwrap()).unwrap();
        let host_slot = &j_slots.get("slots").and_then(JsonVal::as_arr).unwrap()[0];
        for field in [
            "band_bandwidth_hz",
            "band_lr_correlation",
            "band_lr_energy_weights",
        ] {
            assert_eq!(
                host_slot
                    .get(field)
                    .and_then(JsonVal::as_arr)
                    .unwrap()
                    .len(),
                48,
                "expected 48 bands for {field} in GET /api/slots"
            );
        }

        // 3. POST /api/preview emits X-Input-Sub-Lr-Corr and input_sub_lr_correlation tracking sub_clean_cutoff_hz
        let (h_w90, _) = post_json(
            addr,
            "/api/preview",
            r#"{"mode":"single","host_id":"host","params":{"psycho":{"sub_clean_cutoff_hz":90.0}}}"#,
        );
        assert!(h_w90.starts_with("HTTP/1.1 200 OK"));
        let hdr_in90: f64 = header_val(&h_w90, "X-Input-Sub-Lr-Corr")
            .expect("X-Input-Sub-Lr-Corr on binary /api/preview")
            .parse()
            .unwrap();
        assert!(
            hdr_in90 > 0.75,
            "expected <90 Hz input sub L/R corr > 0.75, got {hdr_in90}"
        );

        let (h_j90, b_j90) = post_json(
            addr,
            "/api/preview?telemetry=json",
            r#"{"mode":"single","host_id":"host","params":{"psycho":{"sub_clean_cutoff_hz":90.0}}}"#,
        );
        assert!(h_j90.starts_with("HTTP/1.1 200 OK"));
        let j_90 = MiniJson::parse(std::str::from_utf8(&b_j90).unwrap()).unwrap();
        let json_in90 = j_90
            .get("sculpted_profile")
            .and_then(|p| p.get("input_sub_lr_correlation"))
            .and_then(JsonVal::as_f64)
            .unwrap();
        assert!((hdr_in90 - json_in90).abs() < 1e-3);

        let (h_j160, b_j160) = post_json(
            addr,
            "/api/preview?telemetry=json",
            r#"{"mode":"single","host_id":"host","params":{"psycho":{"sub_clean_cutoff_hz":160.0,"sub_clean_strength":1.0,"sub_mono_fold":true}}}"#,
        );
        assert!(h_j160.starts_with("HTTP/1.1 200 OK"));
        let hdr_in160: f64 = header_val(&h_j160, "X-Input-Sub-Lr-Corr")
            .unwrap()
            .parse()
            .unwrap();
        let j_160 = MiniJson::parse(std::str::from_utf8(&b_j160).unwrap()).unwrap();
        let json_in160 = j_160
            .get("sculpted_profile")
            .and_then(|p| p.get("input_sub_lr_correlation"))
            .and_then(JsonVal::as_f64)
            .unwrap();
        assert!((hdr_in160 - json_in160).abs() < 1e-3);
        assert!(
            hdr_in160 < 0.0 && (hdr_in90 - hdr_in160) > 0.8,
            "expected <160 Hz input corr < 0 tracking cutoff change: in90={hdr_in90}, in160={hdr_in160}"
        );

        // 4. Out-of-range numeric inputs (SculptParams & ChimeraParams) emit X-Sculpt-Warnings / warnings on /api/preview, /api/export, /api/bounce
        let (h_pw, b_pw) = post_json(
            addr,
            "/api/preview?telemetry=json",
            r#"{"mode":"single","host_id":"host","params":{"macros":{"pitch_shift_erb":999.0},"nonlinear":{"squeeze_amount":2.5}}}"#,
        );
        assert!(h_pw.starts_with("HTTP/1.1 200 OK"));
        let pw_hdr = header_val(&h_pw, "X-Sculpt-Warnings").unwrap();
        assert!(pw_hdr.contains("pitch_shift_erb value 999"));
        assert!(pw_hdr.contains("squeeze_amount value 2.5"));
        let j_pw = MiniJson::parse(std::str::from_utf8(&b_pw).unwrap()).unwrap();
        assert!(
            j_pw.get("warnings")
                .and_then(JsonVal::as_arr)
                .unwrap()
                .len()
                >= 2
        );

        let (h_da, _) = post_json(
            addr,
            "/api/analyze",
            r#"{"path":"demo:corner2","slot":"donor","max_seconds":0.25}"#,
        );
        assert!(h_da.starts_with("HTTP/1.1 200 OK"));

        let (h_ew, b_ew) = post_json(
            addr,
            "/api/export",
            r#"{"mode":"chimera","host_id":"host","donor_id":"donor","bit_depth":24,"params":{"extreme_physics":true,"nonlinear":{"warmth_drive":99.0}},"chimera":{"body_from_donor":1.5}}"#,
        );
        assert!(h_ew.starts_with("HTTP/1.1 200 OK"));
        let ew_hdr = header_val(&h_ew, "X-Sculpt-Warnings").unwrap();
        assert!(ew_hdr.contains("warmth_drive value 99"));
        assert!(ew_hdr.contains("body_from_donor value 1.5"));
        let j_ew = MiniJson::parse(std::str::from_utf8(&b_ew).unwrap()).unwrap();
        assert!(
            j_ew.get("warnings")
                .and_then(JsonVal::as_arr)
                .unwrap()
                .len()
                >= 2
        );

        let (h_bw, b_bw) = post_json(
            addr,
            "/api/bounce",
            r#"{"target_slot":"host","mode":"chimera","host_id":"host","donor_id":"donor","params":{"macros":{"pitch_shift_erb":999.0}},"chimera":{"dust_from_donor":-0.5}}"#,
        );
        assert!(h_bw.starts_with("HTTP/1.1 200 OK"));
        let bw_hdr = header_val(&h_bw, "X-Sculpt-Warnings").unwrap();
        assert!(bw_hdr.contains("pitch_shift_erb value 999"));
        assert!(bw_hdr.contains("dust_from_donor value -0.5"));
        let j_bw = MiniJson::parse(std::str::from_utf8(&b_bw).unwrap()).unwrap();
        assert!(
            j_bw.get("warnings")
                .and_then(JsonVal::as_arr)
                .unwrap()
                .len()
                >= 2
        );
    }
}
