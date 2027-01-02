//! iOS may give an app's folder another path when the app is updated, and nplay
//! knows its files by their full path. So it remembers where the folder was, and
//! on finding it somewhere else corrects what it has written down.

use rusqlite::{params, Connection};

/// Everywhere the library keeps a path.
const PATHS: [(&str, &str); 7] = [
    ("albums", "dir"),
    ("albums", "cover_path"),
    ("tracks", "path"),
    ("acknowledged", "path"),
    ("stars", "mix_path"),
    ("elsewhere", "dir"),
    ("elsewhere", "cover_path"),
];

/// All of it or nothing. Paths outside `was` stay as they are.
pub fn follow(conn: &Connection, was: &str, now: &str) -> rusqlite::Result<usize> {
    let t = conn.unchecked_transaction()?;
    let mut n = 0;
    for (table, column) in PATHS {
        n += t.execute(
            &format!(
                "UPDATE {table} SET {column} = ?2 || substr({column}, length(?1) + 1)
                 WHERE substr({column}, 1, length(?1) + 1) = ?1 || '/'"
            ),
            params![was, now],
        )?;
    }
    t.commit()?;
    Ok(n)
}

/// The same for what the window remembers, and run before it reads any of it.
#[cfg_attr(not(target_os = "ios"), allow(dead_code))]
pub fn for_window(now: &str) -> String {
    let now = serde_json::Value::from(now);
    format!(
        r#"(() => {{
  window.nplayOnIos = true;
  const key = "nplay.home", now = {now}, was = localStorage.getItem(key);
  if (was && was !== now)
    for (const k of Object.keys(localStorage)) {{
      const v = localStorage.getItem(k);
      if (v.includes(was + "/")) localStorage.setItem(k, v.split(was + "/").join(now + "/"));
    }}
  localStorage.setItem(key, now);
}})();"#
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_path_follows_and_nothing_else_does() {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(crate::SCHEMA).unwrap();
        c.execute_batch(crate::place::SCHEMA).unwrap();
        c.execute_batch(crate::stars::SCHEMA).unwrap();
        c.execute_batch(
            "INSERT INTO albums (id, artist, album, dir, cover_path) VALUES
               (1, 'Ä', 'B', '/app/one/Documents/Ä/B', '/app/one/Documents/Ä/B/cover.jpg'),
               (2, 'C', 'D', '/app/one-more/C/D', NULL);
             INSERT INTO tracks (album_id, path, title) VALUES
               (1, '/app/one/Documents/Ä/B/1.flac', '1'), (2, '/app/one-more/C/D/1.flac', '1');
             INSERT INTO acknowledged (path) VALUES ('/app/one/Documents/Ä/B/1.flac');
             INSERT INTO stars (artist, title, mix_path) VALUES ('a', 't', '/app/one/Documents/mix.mp3');
             INSERT INTO elsewhere (artist, album, dir, cover_path) VALUES ('E', 'F', 'E/F', '/app/one/Library/small/1.jpg');",
        )
        .unwrap();
        assert_eq!(follow(&c, "/app/one", "/new/two").unwrap(), 6);
        let all = |q: &str| -> Vec<String> {
            c.prepare(q).unwrap().query_map([], |r| r.get(0)).unwrap().collect::<Result<_, _>>().unwrap()
        };
        assert_eq!(all("SELECT path FROM tracks ORDER BY album_id"), ["/new/two/Documents/Ä/B/1.flac", "/app/one-more/C/D/1.flac"]);
        assert_eq!(all("SELECT dir FROM albums ORDER BY id"), ["/new/two/Documents/Ä/B", "/app/one-more/C/D"]);
        assert_eq!(all("SELECT mix_path FROM stars"), ["/new/two/Documents/mix.mp3"]);
        assert_eq!(all("SELECT dir || '|' || cover_path FROM elsewhere"), ["E/F|/new/two/Library/small/1.jpg"]);
        assert_eq!(follow(&c, "/app/one", "/new/two").unwrap(), 0, "once is enough");
    }
}
