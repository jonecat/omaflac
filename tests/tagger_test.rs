use lofty::file::TaggedFileExt;
use omaflac::library::tagger::write_tags_to_file;
use omaflac::library::track::Track;
use std::fs;
use std::path::PathBuf;

#[test]
fn test_atomic_tagging_preserves_audio_and_updates_metadata() {
    // Find a sample audio file in /home/jon/Music
    let candidates = [
        "/home/jon/Music/Jim Guthrie/Jim Guthrie - Sword & Sworcery LP - The Ballad of the Space Babies - 25 How We Get Old (Bonus Track).flac",
        "/home/jon/Music/Pink Floyd/The Dark Side of the Moon/01 - Speak to Me.flac",
    ];

    let source = candidates.iter().find(|p| std::path::Path::new(p).exists());
    let source_path = match source {
        Some(p) => PathBuf::from(p),
        None => return, // Skip test if sample audio is not present in environment
    };

    let temp_dir = std::env::temp_dir();
    let test_file = temp_dir.join(format!("test_tagger_{}.flac", rand::random::<u64>()));
    fs::copy(&source_path, &test_file).expect("Failed to copy source audio file");

    let orig_meta = fs::metadata(&test_file).expect("Failed to read metadata");
    let orig_size = orig_meta.len();
    assert!(orig_size > 10_000, "Source file must be realistic audio");

    let track = Track {
        id: "test-track-1".into(),
        path: test_file.clone(),
        title: "Test Safe Title".into(),
        artist: "Test Safe Artist".into(),
        album: "Test Safe Album".into(),
        album_artist: Some("Test Safe Album Artist".into()),
        genre: Some("Audiophile Electronic".into()),
        year: Some(2025),
        release_date: None,
        track_number: Some(7),
        disc_number: Some(1),
        duration_secs: 120,
        format: "flac".into(),
        sample_rate: Some(44100),
        bit_depth: Some(16),
        bitrate_kbps: Some(800),
        has_cover_art: false,
        file_size: Some(orig_size),
        modified_secs: None,
        dynamic_range: None,
    };

    let result = write_tags_to_file(&track);
    assert!(result.is_ok(), "write_tags_to_file failed: {:?}", result.err());

    let new_meta = fs::metadata(&test_file).expect("File should still exist after tagging");
    let new_size = new_meta.len();

    // Verify audio data was NOT truncated (must be close to original size, never a 42-byte stub)
    assert!(
        new_size >= orig_size / 2,
        "File size truncated! Original: {}, New: {}",
        orig_size,
        new_size
    );

    // Verify lofty or probe reads the updated metadata correctly
    let tagged = lofty::probe::Probe::open(&test_file)
        .expect("Probe failed")
        .read()
        .expect("Read tagged file failed");
    let tag = tagged.primary_tag().or_else(|| tagged.first_tag()).expect("Should have tags");

    use lofty::tag::Accessor;
    assert_eq!(tag.title().as_deref(), Some("Test Safe Title"));
    assert_eq!(tag.artist().as_deref(), Some("Test Safe Artist"));
    assert_eq!(tag.album().as_deref(), Some("Test Safe Album"));
    assert_eq!(tag.year(), Some(2025));

    // Cleanup
    let _ = fs::remove_file(&test_file);
}
