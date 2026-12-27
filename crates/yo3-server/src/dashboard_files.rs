//! The dashboard's built pages (`npm run build` in `dashboard/`), served by the server itself on its loopback dashboard
//! listener (#139): your own server and a host's SSH tunnel need no nginx. A hosted server's nginx serves its own copy
//! and this is off there. The files are read once, at start, from a folder shipped beside the program.
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use axum::{body::Bytes, http::{HeaderName, HeaderValue, Method, StatusCode, Uri, header}, response::{IntoResponse, Response}};

/// The most a folder of pages may hold (the build is about 1.2 MB).
const MOST: u64 = 32 << 20;
/// nginx's policy for the same files (`deploy/nginx/yo3-security.conf`; a test compares them).
pub const POLICY: &str = "default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; font-src 'self'; connect-src 'self'; form-action 'self'; frame-ancestors 'none'; base-uri 'none'";

/// The pages, by their address.
pub struct Pages(HashMap<String, (Bytes, &'static str)>);

/// The folder shipped beside this program, if it holds the pages.
pub fn beside_program() -> Option<PathBuf> {
    let dir = std::env::current_exe().ok()?.parent()?.join("dashboard");
    dir.join("index.html").is_file().then_some(dir)
}

fn content_type(name: &str) -> Option<&'static str> {
    Some(match name.rsplit_once('.')?.1 {
        "html" => "text/html; charset=utf-8", "js" => "text/javascript; charset=utf-8", "css" => "text/css; charset=utf-8",
        "json" => "application/json", "png" => "image/png", "svg" => "image/svg+xml", "ttf" => "font/ttf", "woff2" => "font/woff2",
        "txt" => "text/plain; charset=utf-8", _ => return None,
    })
}

impl Pages {
    /// The pages in `dir`: its regular files of the types a build holds. An error when it is not a build.
    pub fn read(dir: &Path) -> anyhow::Result<Pages> {
        let (mut files, mut size, mut folders) = (HashMap::new(), 0, vec![(dir.to_path_buf(), String::new())]);
        while let Some((folder, under)) = folders.pop() {
            for entry in std::fs::read_dir(&folder).map_err(|e| anyhow::anyhow!("dashboard pages {}: {e}", folder.display()))? {
                let entry = entry?;
                let (kind, name) = (entry.file_type()?, entry.file_name().to_string_lossy().into_owned());
                let path = format!("{under}/{name}");
                if kind.is_dir() { folders.push((entry.path(), path)); continue }
                let Some(content) = content_type(&name).filter(|_| kind.is_file()) else { continue };
                size += entry.metadata()?.len();
                anyhow::ensure!(size <= MOST, "dashboard pages {}: more than {} MB", dir.display(), MOST >> 20);
                files.insert(path, (Bytes::from(std::fs::read(entry.path())?), content));
            }
        }
        anyhow::ensure!(files.contains_key("/index.html"), "dashboard pages {}: no index.html (npm run build in dashboard/)", dir.display());
        Ok(Pages(files))
    }

    /// The answer for an address that is no API route: a file, the app itself for one of its own addresses, else none.
    pub fn answer(&self, method: &Method, uri: &Uri) -> Option<Response> {
        let path = uri.path();
        if !matches!(*method, Method::GET | Method::HEAD) || path.starts_with("/panel") || path.starts_with("/api/") { return None }
        let (file, app) = match self.0.get(path) {
            Some(file) => (file, path == "/index.html"),
            // The app's addresses (/accounts/7) have no dot; a missing file must say so, not answer with a page.
            None if !path.contains('.') && !path.starts_with("/assets/") && !path.starts_with("/fonts/") => (self.0.get("/index.html")?, true),
            None => return None,
        };
        // A build's asset names carry their content's hash; everything else is asked for again.
        let cache = if !app && path.starts_with("/assets/") && !path.ends_with(".json") { "public, max-age=31536000, immutable" } else { "no-cache" };
        let mut response = (StatusCode::OK, file.0.clone()).into_response();
        for (name, value) in [("content-type", file.1), ("content-security-policy", POLICY), ("x-content-type-options", "nosniff"),
            ("referrer-policy", "no-referrer"), ("x-frame-options", "DENY"), ("cache-control", cache)] {
            response.headers_mut().insert(HeaderName::from_static(name), HeaderValue::from_static(value));
        }
        response.headers_mut().insert(header::CONTENT_LENGTH, HeaderValue::from(file.0.len()));
        Some(response)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pages_carry_nginxs_policy() {
        let nginx = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../deploy/nginx/yo3-security.conf")).unwrap();
        assert!(nginx.contains(&format!("Content-Security-Policy \"{POLICY}\"")), "{nginx}");
    }

    #[test]
    fn a_page_a_file_and_an_app_address_are_told_apart() {
        let dir = std::env::temp_dir().join(format!("yo3-pages-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("assets")).unwrap();
        assert!(Pages::read(&dir).is_err(), "not a build");
        for (name, body) in [("index.html", "<app>"), ("assets/a-1.js", "js"), ("assets/v.json", "{}"), ("secret.db", "no")] { std::fs::write(dir.join(name), body).unwrap() }
        let pages = Pages::read(&dir).unwrap();
        let get = |path: &str| pages.answer(&Method::GET, &path.parse().unwrap()).map(|r| {
            (r.headers()["content-type"].to_str().unwrap().split(';').next().unwrap().to_owned(), r.headers()["cache-control"].to_str().unwrap().contains("immutable")) });
        for app in ["/", "/index.html", "/accounts/7", "/settings"] { assert_eq!(get(app), Some(("text/html".into(), false)), "{app}") }
        assert_eq!(get("/assets/a-1.js"), Some(("text/javascript".into(), true)));
        assert_eq!(get("/assets/v.json"), Some(("application/json".into(), false)));
        for none in ["/assets/gone.js", "/assets/gone", "/secret.db", "/panel/", "/panel/backups", "/api/admin/v1/status"] {
            assert_eq!(get(none), None, "{none}");
        }
        assert!(pages.answer(&Method::POST, &"/".parse().unwrap()).is_none());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
