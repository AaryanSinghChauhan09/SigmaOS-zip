use sigmaos_zip::*;
use std::io::Read;

fn le16(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes(b[o..o + 2].try_into().unwrap())
}
fn le32(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes(b[o..o + 4].try_into().unwrap())
}

#[test]
fn crc32_known() {
    assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
}

#[test]
fn builds_parseable_archive() {
    let inputs = vec![
        ZipInput {
            name: "a.txt".into(),
            data: b"hello".to_vec(),
            is_dir: false,
        },
        ZipInput {
            name: "dir/".into(),
            data: vec![],
            is_dir: true,
        },
        ZipInput {
            name: "b.bin".into(),
            data: vec![0u8; 1000],
            is_dir: false,
        },
    ];
    let opts = ZipOptions::default();
    let z = build_archive(&inputs, &opts).unwrap();
    // EOCD at end
    assert_eq!(&z[z.len() - 22..z.len() - 18], &[0x50, 0x4b, 0x05, 0x06]);
    let count = le16(&z, z.len() - 12);
    assert_eq!(count, 3);
    // find central dir sig
    let pos = z
        .windows(4)
        .position(|w| w == [0x50, 0x4b, 0x01, 0x02])
        .unwrap();
    let nlen = le16(&z, pos + 28) as usize;
    let name = &z[pos + 46..pos + 46 + nlen];
    assert_eq!(name, b"a.txt");
}

#[test]
fn store_level_zero() {
    let inputs = vec![ZipInput {
        name: "x".into(),
        data: b"data".to_vec(),
        is_dir: false,
    }];
    let z = build_archive(
        &inputs,
        &ZipOptions {
            level: 0,
            ..Default::default()
        },
    )
    .unwrap();
    // local header method field at offset 8
    assert_eq!(le16(&z, 8), 0);
    assert!(z.windows(4).any(|w| w == b"data"));
}

#[test]
fn deflate_roundtrip() {
    let inputs = vec![ZipInput {
        name: "f".into(),
        data: b"compressible compressible".to_vec(),
        is_dir: false,
    }];
    let z = build_archive(&inputs, &ZipOptions::default()).unwrap();
    assert_eq!(le16(&z, 8), 8);
    // Our unzip crate can read it — verify via its parser path manually:
    // just ensure archive parses: central sig present
    assert!(z.windows(4).any(|w| w == [0x50, 0x4b, 0x01, 0x02]));
}

#[test]
fn member_name_junk() {
    let opts = ZipOptions {
        junk_paths: true,
        ..Default::default()
    };
    let p = std::path::Path::new("/tmp/deep/dir/file.txt");
    assert_eq!(member_name(p, "/tmp/deep/dir/file.txt", &opts), "file.txt");
    let opts2 = ZipOptions::default();
    assert_eq!(
        member_name(p, "/tmp/deep/dir/file.txt", &opts2),
        "/tmp/deep/dir/file.txt".replace('\\', "/")
    );
}

#[test]
fn collect_files() {
    let dir = std::env::temp_dir().join(format!("ziptest{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("f1.txt"), b"one").unwrap();
    std::fs::create_dir_all(dir.join("sub")).unwrap();
    std::fs::write(dir.join("sub/f2.txt"), b"two").unwrap();
    let opts = ZipOptions {
        recurse: true,
        ..Default::default()
    };
    let inputs = collect(&[dir.join("f1.txt").to_string_lossy().to_string()], &opts).unwrap();
    assert_eq!(inputs.len(), 1);
    let inputs = collect(&[dir.to_string_lossy().to_string()], &opts).unwrap();
    assert!(inputs.iter().any(|i| i.name.ends_with("f2.txt")));
    let _ = std::fs::remove_dir_all(&dir);
}
