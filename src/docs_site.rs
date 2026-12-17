use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::diagnostic::TranspileError;
use crate::spec::data_specs_dir;

pub const DOC_OVERVIEW: &str = include_str!("../README.md");
pub const DOC_LEARN: &str = include_str!("../docs/learn.md");
pub const DOC_READABLE: &str = include_str!("../docs/readable-toml-guide.md");
pub const DOC_SPEC: &str = include_str!("../docs/toml-spec-reference.md");
pub const DOC_GUIDE: &str = include_str!("../docs/creating-a-language.md");
pub const DOC_EDITOR: &str = include_str!("../docs/editor-integration.md");

struct DocSection {
    id: &'static str,
    title: &'static str,
    subtitle: &'static str,
    markdown: &'static str,
}

const SECTIONS: &[DocSection] = &[
    DocSection {
        id: "overview",
        title: "Overview & CLI",
        subtitle: "Installation, CLI commands, and quick start",
        markdown: DOC_OVERVIEW,
    },
    DocSection {
        id: "learn",
        title: "Learn Transcrpt",
        subtitle: "Step-by-step lessons to build your first language",
        markdown: DOC_LEARN,
    },
    DocSection {
        id: "readable",
        title: "Readable TOML Guide",
        subtitle: "Pattern-by-Example SOURCE => TARGET syntax",
        markdown: DOC_READABLE,
    },
    DocSection {
        id: "spec",
        title: "TOML Spec Reference",
        subtitle: "Complete lexer, parser, transform, emit, and toolchain schema",
        markdown: DOC_SPEC,
    },
    DocSection {
        id: "guide",
        title: "Creating a Language",
        subtitle: "Step-by-step tutorial for custom languages",
        markdown: DOC_GUIDE,
    },
    DocSection {
        id: "editor",
        title: "Editor & LSP",
        subtitle: "VS Code / VSCodium extension, live autocorrect, and LSP setup",
        markdown: DOC_EDITOR,
    },
];

pub fn default_docs_path() -> Result<PathBuf, TranspileError> {
    let specs_dir = data_specs_dir().ok_or_else(|| {
        TranspileError::Io("Could not determine transcrpt data directory".to_string())
    })?;
    let share_dir = specs_dir.parent().ok_or_else(|| {
        TranspileError::Io("Could not determine transcrpt data directory".to_string())
    })?;
    Ok(share_dir.join("docs").join("index.html"))
}

pub fn topics_listing() -> String {
    [
        "Available documentation topics:",
        "  overview  Project overview, installation, and CLI reference (default)",
        "  learn     Step-by-step lessons teaching how to design and test languages",
        "  readable  Pattern-by-Example readable TOML syntax guide",
        "  spec      Complete TOML spec schema ([lexer], [grammar], [[transforms]], [emit], [toolchain])",
        "  guide     Advanced manual spec tutorial",
        "  editor    Built-in LSP server and VS Code / VSCodium extension setup",
        "  all       Print all documentation sections combined",
        "",
        "Usage:",
        "  transcrpt docs                   Open interactive offline HTML docs in browser",
        "  transcrpt docs <topic>           Open HTML docs scrolled to <topic>",
        "  transcrpt docs --write [path]    Generate standalone offline HTML file",
        "  transcrpt docs serve [--port N]  Serve docs on localhost (default port 7878)",
        "  transcrpt docs --plain [topic]   Print raw Markdown to terminal",
        "",
    ]
    .join("\n")
}

pub fn normalize_topic(topic: &str) -> Option<&'static str> {
    match topic {
        "overview" | "readme" => Some("overview"),
        "learn" | "lessons" | "course" => Some("learn"),
        "readable" | "sugar" | "pattern" | "simple" => Some("readable"),
        "spec" | "reference" | "toml" => Some("spec"),
        "guide" | "tutorial" | "create" => Some("guide"),
        "editor" | "lsp" | "vscode" => Some("editor"),
        _ => None,
    }
}

pub fn plain_doc_text(topic: &str) -> Result<String, TranspileError> {
    match topic {
        "overview" | "readme" => Ok(format!(
            "{DOC_OVERVIEW}\n---\nMore topics: `transcrpt docs --plain learn` | `readable` | `spec` | `guide` | `editor` | `all` | `topics`\n"
        )),
        "learn" | "lessons" | "course" => Ok(DOC_LEARN.to_string()),
        "readable" | "sugar" | "pattern" | "simple" => Ok(DOC_READABLE.to_string()),
        "spec" | "reference" | "toml" => Ok(DOC_SPEC.to_string()),
        "guide" | "tutorial" | "create" => Ok(DOC_GUIDE.to_string()),
        "editor" | "lsp" | "vscode" => Ok(DOC_EDITOR.to_string()),
        "all" => Ok(format!(
            "{DOC_OVERVIEW}\n---\n\n{DOC_LEARN}\n---\n\n{DOC_READABLE}\n---\n\n{DOC_SPEC}\n---\n\n{DOC_GUIDE}\n---\n\n{DOC_EDITOR}"
        )),
        "topics" | "list" => Ok(topics_listing()),
        other => Err(TranspileError::Spec(format!(
            "Unknown docs topic '{other}'. Valid topics: overview, learn, readable, spec, guide, editor, all, topics"
        ))),
    }
}

pub fn write_docs_html(dest: &Path) -> Result<PathBuf, TranspileError> {
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).map_err(|e| {
            TranspileError::Io(format!("Failed to create {}: {e}", parent.display()))
        })?;
    }
    let html = build_html_docs();
    fs::write(dest, html)
        .map_err(|e| TranspileError::Io(format!("Failed to write {}: {e}", dest.display())))?;
    Ok(dest.to_path_buf())
}

pub fn open_docs_in_browser(topic: Option<&str>) -> Result<PathBuf, TranspileError> {
    let dest = default_docs_path()?;
    write_docs_html(&dest)?;
    let abs = dest.canonicalize().unwrap_or_else(|_| dest.clone());
    let mut url = format!("file://{}", abs.display());
    if let Some(t) = topic {
        let sec = normalize_topic(t).ok_or_else(|| {
            TranspileError::Spec(format!(
                "Unknown docs topic '{t}'. Valid topics: overview, readable, spec, guide, editor, all, topics"
            ))
        })?;
        url.push('#');
        url.push_str(sec);
    }
    if !launch_browser(&url) {
        println!("Documentation written to {}", abs.display());
        println!("Open in your browser: {url}");
    } else {
        println!("Opened transcrpt documentation in browser: {url}");
    }
    Ok(abs)
}

pub fn serve_docs(port: u16) -> Result<(), TranspileError> {
    let html = build_html_docs();
    let addr = format!("127.0.0.1:{port}");
    let listener = TcpListener::bind(&addr).map_err(|e| {
        TranspileError::Io(format!("Failed to bind docs server on {addr}: {e}"))
    })?;
    let bound_port = listener
        .local_addr()
        .map(|a| a.port())
        .unwrap_or(port);
    let url = format!("http://127.0.0.1:{bound_port}/");
    println!("Serving transcrpt documentation at {url}");
    println!("Press Ctrl+C to stop.");
    let _ = launch_browser(&url);

    for stream in listener.incoming() {
        let Ok(mut stream) = stream else {
            continue;
        };
        let mut buf = [0u8; 2048];
        let _ = stream.read(&mut buf);
        let resp = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\nCache-Control: no-cache\r\n\r\n{}",
            html.len(),
            html
        );
        let _ = stream.write_all(resp.as_bytes());
        let _ = stream.flush();
    }
    Ok(())
}

fn launch_browser(url: &str) -> bool {
    if std::env::var_os("TRANSCRPT_NO_BROWSER").is_some() {
        return false;
    }
    #[cfg(target_os = "linux")]
    let openers = ["xdg-open", "gio"];
    #[cfg(target_os = "macos")]
    let openers = ["open"];
    #[cfg(target_os = "windows")]
    let openers = ["cmd"];

    for bin in openers {
        let mut cmd = Command::new(bin);
        if bin == "gio" {
            cmd.arg("open");
        } else if bin == "cmd" {
            cmd.args(["/C", "start", ""]);
        }
        cmd.arg(url)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        if let Ok(mut child) = cmd.spawn() {
            // Do not block the CLI waiting for a browser window.
            let _ = child.try_wait();
            return true;
        }
    }
    false
}

pub fn build_html_docs() -> String {
    let mut nav_items = String::new();
    let mut content_sections = String::new();
    let mut search_index = String::from("[");
    let mut first_search = true;

    for (idx, sec) in SECTIONS.iter().enumerate() {
        let (body_html, headings) = markdown_to_html(sec.markdown, sec.id);
        let active_cls = if idx == 0 { " active" } else { "" };

        nav_items.push_str(&format!(
            "<div class=\"nav-group\" data-section=\"{id}\">\
             <a class=\"nav-link{active}\" href=\"#{id}\" data-target=\"{id}\">{title}</a>\
             <div class=\"nav-sub\">",
            id = sec.id,
            active = active_cls,
            title = escape_html(sec.title),
        ));
        for (h_id, h_text) in &headings {
            nav_items.push_str(&format!(
                "<a class=\"nav-sublink\" href=\"#{h_id}\" data-target=\"{sec_id}\">{text}</a>",
                h_id = h_id,
                sec_id = sec.id,
                text = escape_html(h_text),
            ));
        }
        nav_items.push_str("</div></div>\n");

        content_sections.push_str(&format!(
            "<section id=\"{id}\" class=\"doc-section\">\
             <div class=\"section-badge\">{subtitle}</div>\
             {body}\
             </section>\n",
            id = sec.id,
            subtitle = escape_html(sec.subtitle),
            body = body_html
        ));

        for (h_id, h_text) in headings {
            if !first_search {
                search_index.push(',');
            }
            first_search = false;
            search_index.push_str(&format!(
                "{{\"id\":{},\"section\":{},\"title\":{}}}",
                json_escape(&h_id),
                json_escape(sec.title),
                json_escape(&h_text),
            ));
        }
    }
    search_index.push(']');

    format!(
        r##"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>transcrpt Documentation</title>
<style>
:root {{
  --bg: #0f1117;
  --bg-elev: #161922;
  --bg-code: #11141c;
  --border: #262b38;
  --text: #e6e9ef;
  --muted: #9aa3b2;
  --accent: #7aa2f7;
  --accent-soft: rgba(122, 162, 247, 0.14);
  --green: #9ece6a;
  --shadow: 0 8px 28px rgba(0, 0, 0, 0.35);
}}
html[data-theme="light"] {{
  --bg: #f6f7fb;
  --bg-elev: #ffffff;
  --bg-code: #f0f2f7;
  --border: #dce1ec;
  --text: #1b2230;
  --muted: #5a657a;
  --accent: #2563eb;
  --accent-soft: rgba(37, 99, 235, 0.10);
  --green: #15803d;
  --shadow: 0 8px 28px rgba(15, 23, 42, 0.08);
}}
* {{ box-sizing: border-box; }}
html, body {{
  margin: 0;
  padding: 0;
  background: var(--bg);
  color: var(--text);
  font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", Inter, Roboto, sans-serif;
  line-height: 1.65;
}}
.layout {{
  display: grid;
  grid-template-columns: 290px minmax(0, 1fr);
  min-height: 100vh;
}}
.sidebar {{
  position: sticky;
  top: 0;
  height: 100vh;
  overflow-y: auto;
  background: var(--bg-elev);
  border-right: 1px solid var(--border);
  padding: 20px 16px;
  display: flex;
  flex-direction: column;
  gap: 14px;
}}
.brand {{
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
}}
.brand-title {{
  font-size: 18px;
  font-weight: 700;
  letter-spacing: -0.02em;
}}
.brand-version {{
  font-size: 11px;
  color: var(--accent);
  background: var(--accent-soft);
  padding: 2px 8px;
  border-radius: 999px;
  font-weight: 600;
}}
.controls {{
  display: flex;
  gap: 8px;
}}
.search-box {{
  width: 100%;
  padding: 8px 11px;
  border-radius: 8px;
  border: 1px solid var(--border);
  background: var(--bg);
  color: var(--text);
  font-size: 13px;
  outline: none;
}}
.search-box:focus {{
  border-color: var(--accent);
}}
.theme-btn {{
  padding: 8px 10px;
  border-radius: 8px;
  border: 1px solid var(--border);
  background: var(--bg);
  color: var(--text);
  cursor: pointer;
  font-size: 12px;
  white-space: nowrap;
}}
.theme-btn:hover {{
  border-color: var(--accent);
}}
.nav-list {{
  display: flex;
  flex-direction: column;
  gap: 6px;
}}
.nav-link {{
  display: block;
  padding: 8px 10px;
  border-radius: 8px;
  color: var(--text);
  text-decoration: none;
  font-weight: 600;
  font-size: 14px;
}}
.nav-link:hover, .nav-link.active {{
  background: var(--accent-soft);
  color: var(--accent);
}}
.nav-sub {{
  display: flex;
  flex-direction: column;
  padding-left: 12px;
  margin-top: 2px;
  border-left: 1px solid var(--border);
  margin-left: 10px;
}}
.nav-sublink {{
  padding: 3px 8px;
  font-size: 12px;
  color: var(--muted);
  text-decoration: none;
  border-radius: 6px;
}}
.nav-sublink:hover {{
  color: var(--text);
  background: var(--accent-soft);
}}
.search-results {{
  display: none;
  flex-direction: column;
  gap: 4px;
  background: var(--bg);
  border: 1px solid var(--border);
  border-radius: 8px;
  padding: 8px;
  max-height: 240px;
  overflow-y: auto;
}}
.search-results.open {{
  display: flex;
}}
.search-hit {{
  display: flex;
  flex-direction: column;
  padding: 6px 8px;
  border-radius: 6px;
  text-decoration: none;
  color: var(--text);
  font-size: 12px;
}}
.search-hit:hover {{
  background: var(--accent-soft);
}}
.search-hit small {{
  color: var(--muted);
  font-size: 11px;
}}
.main {{
  padding: 36px 48px 80px;
  max-width: 980px;
  width: 100%;
  margin: 0 auto;
}}
.doc-section {{
  padding-bottom: 48px;
  margin-bottom: 48px;
  border-bottom: 1px solid var(--border);
}}
.section-badge {{
  display: inline-block;
  font-size: 12px;
  font-weight: 600;
  color: var(--accent);
  background: var(--accent-soft);
  padding: 3px 10px;
  border-radius: 999px;
  margin-bottom: 10px;
}}
h1, h2, h3, h4 {{
  letter-spacing: -0.02em;
  line-height: 1.25;
  margin-top: 1.4em;
  margin-bottom: 0.5em;
  scroll-margin-top: 24px;
}}
h1 {{ font-size: 30px; margin-top: 0.2em; }}
h2 {{ font-size: 22px; border-bottom: 1px solid var(--border); padding-bottom: 6px; }}
h3 {{ font-size: 17px; }}
a {{ color: var(--accent); }}
code {{
  font-family: "JetBrains Mono", "Fira Code", ui-monospace, SFMono-Regular, Menlo, monospace;
  font-size: 0.9em;
  background: var(--bg-code);
  border: 1px solid var(--border);
  padding: 1px 5px;
  border-radius: 5px;
}}
.code-wrap {{
  position: relative;
  margin: 14px 0;
  border: 1px solid var(--border);
  border-radius: 10px;
  background: var(--bg-code);
  overflow: hidden;
  box-shadow: var(--shadow);
}}
.code-bar {{
  display: flex;
  justify-content: space-between;
  align-items: center;
  padding: 6px 12px;
  border-bottom: 1px solid var(--border);
  font-size: 11px;
  color: var(--muted);
  text-transform: uppercase;
  letter-spacing: 0.05em;
}}
.copy-btn {{
  background: var(--bg-elev);
  color: var(--text);
  border: 1px solid var(--border);
  border-radius: 6px;
  padding: 2px 9px;
  font-size: 11px;
  cursor: pointer;
  text-transform: none;
  letter-spacing: 0;
}}
.copy-btn:hover {{ border-color: var(--accent); color: var(--accent); }}
.copy-btn.copied {{ color: var(--green); border-color: var(--green); }}
pre {{
  margin: 0;
  padding: 14px 16px;
  overflow-x: auto;
}}
pre code {{
  border: none;
  background: transparent;
  padding: 0;
  font-size: 13px;
  line-height: 1.5;
}}
table {{
  width: 100%;
  border-collapse: collapse;
  margin: 16px 0;
  font-size: 14px;
}}
th, td {{
  border: 1px solid var(--border);
  padding: 8px 12px;
  text-align: left;
  vertical-align: top;
}}
th {{
  background: var(--bg-elev);
  font-weight: 600;
}}
blockquote {{
  margin: 14px 0;
  padding: 8px 14px;
  border-left: 3px solid var(--accent);
  background: var(--accent-soft);
  border-radius: 0 8px 8px 0;
}}
ul, ol {{ padding-left: 22px; }}
li {{ margin: 4px 0; }}
hr {{ border: none; border-top: 1px solid var(--border); margin: 24px 0; }}
@media (max-width: 900px) {{
  .layout {{ grid-template-columns: 1fr; }}
  .sidebar {{ position: static; height: auto; border-right: none; border-bottom: 1px solid var(--border); }}
  .main {{ padding: 24px 18px 60px; }}
}}
</style>
</head>
<body>
<div class="layout">
  <aside class="sidebar">
    <div class="brand">
      <span class="brand-title">transcrpt</span>
      <span class="brand-version">v{version}</span>
    </div>
    <div class="controls">
      <input id="search" class="search-box" type="search" placeholder="Search docs (/ or Ctrl+K)..." autocomplete="off">
      <button id="themeBtn" class="theme-btn" type="button" title="Toggle light/dark theme">Theme</button>
    </div>
    <div id="searchResults" class="search-results"></div>
    <nav class="nav-list">
      {nav_items}
    </nav>
  </aside>
  <main class="main">
    {content_sections}
  </main>
</div>
<script>
(function() {{
  const index = {search_index};
  const root = document.documentElement;
  const saved = localStorage.getItem('transcrpt-docs-theme');
  if (saved) {{
    root.setAttribute('data-theme', saved);
  }} else if (window.matchMedia && window.matchMedia('(prefers-color-scheme: light)').matches) {{
    root.setAttribute('data-theme', 'light');
  }}
  const themeBtn = document.getElementById('themeBtn');
  function syncThemeLabel() {{
    const isLight = root.getAttribute('data-theme') === 'light';
    themeBtn.textContent = isLight ? 'Dark' : 'Light';
  }}
  syncThemeLabel();
  themeBtn.addEventListener('click', () => {{
    const next = root.getAttribute('data-theme') === 'light' ? 'dark' : 'light';
    root.setAttribute('data-theme', next);
    localStorage.setItem('transcrpt-docs-theme', next);
    syncThemeLabel();
  }});

  const searchInput = document.getElementById('search');
  const resultsBox = document.getElementById('searchResults');
  document.addEventListener('keydown', (e) => {{
    if ((e.key === '/' && document.activeElement !== searchInput) || ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'k')) {{
      e.preventDefault();
      searchInput.focus();
      searchInput.select();
    }} else if (e.key === 'Escape' && document.activeElement === searchInput) {{
      searchInput.value = '';
      resultsBox.classList.remove('open');
      searchInput.blur();
    }}
  }});

  function escapeText(s) {{
    return s.replace(/[&<>]/g, c => ({{'&':'&amp;','<':'&lt;','>':'&gt;'}}[c]));
  }}

  searchInput.addEventListener('input', () => {{
    const q = searchInput.value.trim().toLowerCase();
    if (!q) {{
      resultsBox.classList.remove('open');
      resultsBox.innerHTML = '';
      return;
    }}
    const hits = [];
    for (const item of index) {{
      if (item.title.toLowerCase().includes(q) || item.section.toLowerCase().includes(q)) {{
        hits.push(item);
      }}
      if (hits.length >= 14) break;
    }}
    if (hits.length === 0) {{
      document.querySelectorAll('.doc-section').forEach(sec => {{
        if (sec.textContent.toLowerCase().includes(q) && hits.length < 6) {{
          hits.push({{ id: sec.id, section: 'Full-text match', title: sec.querySelector('h1')?.textContent || sec.id }});
        }}
      }});
    }}
    resultsBox.innerHTML = hits.length
      ? hits.map(h => `<a class="search-hit" href="#${{h.id}}"><span>${{escapeText(h.title)}}</span><small>${{escapeText(h.section)}}</small></a>`).join('')
      : '<div class="search-hit"><small>No matching headings or text</small></div>';
    resultsBox.classList.add('open');
  }});

  document.querySelectorAll('.copy-btn').forEach(btn => {{
    btn.addEventListener('click', async () => {{
      const code = btn.closest('.code-wrap').querySelector('pre code').textContent;
      try {{
        await navigator.clipboard.writeText(code);
        btn.textContent = 'Copied!';
        btn.classList.add('copied');
        setTimeout(() => {{
          btn.textContent = 'Copy';
          btn.classList.remove('copied');
        }}, 1400);
      }} catch (_) {{}}
    }});
  }});

  const links = document.querySelectorAll('.nav-link');
  const sections = document.querySelectorAll('.doc-section');
  const io = new IntersectionObserver((entries) => {{
    for (const entry of entries) {{
      if (entry.isIntersecting) {{
        links.forEach(l => l.classList.toggle('active', l.dataset.target === entry.target.id));
      }}
    }}
  }}, {{ rootMargin: '-20% 0px -70% 0px' }});
  sections.forEach(s => io.observe(s));
}})();
</script>
</body>
</html>
"##,
        version = env!("CARGO_PKG_VERSION"),
        nav_items = nav_items,
        content_sections = content_sections,
        search_index = search_index,
    )
}

fn markdown_to_html(md: &str, section_id: &str) -> (String, Vec<(String, String)>) {
    let lines: Vec<&str> = md.lines().collect();
    let mut out = String::new();
    let mut headings: Vec<(String, String)> = Vec::new();
    let mut i = 0;

    while i < lines.len() {
        let line = lines[i];
        let trimmed = line.trim();

        if trimmed.is_empty() {
            i += 1;
            continue;
        }

        // Fenced code blocks
        if let Some(rest) = trimmed.strip_prefix("```") {
            let lang = rest.trim();
            let display_lang = if lang.is_empty() { "text" } else { lang };
            i += 1;
            let mut code = String::new();
            while i < lines.len() && !lines[i].trim().starts_with("```") {
                code.push_str(lines[i]);
                code.push('\n');
                i += 1;
            }
            if i < lines.len() {
                i += 1;
            }
            out.push_str(&format!(
                "<div class=\"code-wrap\"><div class=\"code-bar\"><span>{}</span>\
                 <button class=\"copy-btn\" type=\"button\">Copy</button></div>\
                 <pre><code>{}</code></pre></div>\n",
                escape_html(display_lang),
                escape_html(code.trim_end_matches('\n'))
            ));
            continue;
        }

        // Headings
        if let Some((level, text)) = parse_heading(trimmed) {
            let slug = slugify(text);
            let id = format!("{section_id}-{slug}");
            if level <= 3 {
                headings.push((id.clone(), text.to_string()));
            }
            out.push_str(&format!(
                "<h{level} id=\"{id}\">{}</h{level}>\n",
                render_inline(text)
            ));
            i += 1;
            continue;
        }

        // Horizontal rule
        if trimmed == "---" || trimmed == "***" {
            out.push_str("<hr>\n");
            i += 1;
            continue;
        }

        // Markdown table
        if trimmed.starts_with('|')
            && i + 1 < lines.len()
            && is_table_separator(lines[i + 1].trim())
        {
            let headers = split_table_row(trimmed);
            i += 2;
            out.push_str("<table><thead><tr>");
            for h in headers {
                out.push_str(&format!("<th>{}</th>", render_inline(h)));
            }
            out.push_str("</tr></thead><tbody>");
            while i < lines.len() && lines[i].trim().starts_with('|') {
                let cells = split_table_row(lines[i].trim());
                out.push_str("<tr>");
                for c in cells {
                    out.push_str(&format!("<td>{}</td>", render_inline(c)));
                }
                out.push_str("</tr>");
                i += 1;
            }
            out.push_str("</tbody></table>\n");
            continue;
        }

        // Blockquote
        if trimmed.starts_with('>') {
            let mut bq = String::new();
            while i < lines.len() && lines[i].trim().starts_with('>') {
                let content = lines[i].trim().trim_start_matches('>').trim_start();
                if !bq.is_empty() {
                    bq.push(' ');
                }
                bq.push_str(content);
                i += 1;
            }
            out.push_str(&format!("<blockquote><p>{}</p></blockquote>\n", render_inline(&bq)));
            continue;
        }

        // Unordered list
        if is_ul_item(trimmed) {
            out.push_str("<ul>\n");
            while i < lines.len() && is_ul_item(lines[i].trim()) {
                let item = &lines[i].trim()[2..];
                out.push_str(&format!("<li>{}</li>\n", render_inline(item)));
                i += 1;
            }
            out.push_str("</ul>\n");
            continue;
        }

        // Ordered list
        if let Some(first_item) = strip_ol_prefix(trimmed) {
            out.push_str("<ol>\n");
            out.push_str(&format!("<li>{}</li>\n", render_inline(first_item)));
            i += 1;
            while i < lines.len() {
                if let Some(item) = strip_ol_prefix(lines[i].trim()) {
                    out.push_str(&format!("<li>{}</li>\n", render_inline(item)));
                    i += 1;
                } else {
                    break;
                }
            }
            out.push_str("</ol>\n");
            continue;
        }

        // Paragraph
        let mut para = String::new();
        while i < lines.len() {
            let cur = lines[i].trim();
            if cur.is_empty()
                || cur.starts_with("```")
                || parse_heading(cur).is_some()
                || cur == "---"
                || cur == "***"
                || cur.starts_with('>')
                || is_ul_item(cur)
                || strip_ol_prefix(cur).is_some()
                || (cur.starts_with('|')
                    && i + 1 < lines.len()
                    && is_table_separator(lines[i + 1].trim()))
            {
                break;
            }
            if !para.is_empty() {
                para.push(' ');
            }
            para.push_str(cur);
            i += 1;
        }
        out.push_str(&format!("<p>{}</p>\n", render_inline(&para)));
    }

    (out, headings)
}

fn parse_heading(line: &str) -> Option<(usize, &str)> {
    let hashes = line.bytes().take_while(|b| *b == b'#').count();
    if (1..=4).contains(&hashes) && line.as_bytes().get(hashes) == Some(&b' ') {
        Some((hashes, line[hashes + 1..].trim()))
    } else {
        None
    }
}

fn is_ul_item(line: &str) -> bool {
    line.starts_with("- ") || line.starts_with("* ")
}

fn strip_ol_prefix(line: &str) -> Option<&str> {
    let digits = line.bytes().take_while(|b| b.is_ascii_digit()).count();
    if digits > 0 && line[digits..].starts_with(". ") {
        Some(line[digits + 2..].trim())
    } else {
        None
    }
}

fn is_table_separator(line: &str) -> bool {
    line.starts_with('|')
        && line.contains('-')
        && line
            .chars()
            .all(|c| matches!(c, '|' | '-' | ':' | ' '))
}

fn split_table_row(line: &str) -> Vec<&str> {
    let trimmed = line.trim().trim_start_matches('|').trim_end_matches('|');
    trimmed.split('|').map(|c| c.trim()).collect()
}

fn render_inline(text: &str) -> String {
    let mut out = String::new();
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;

    while i < chars.len() {
        // Inline code
        if chars[i] == '`' {
            if let Some(end) = chars[i + 1..].iter().position(|c| *c == '`') {
                let code: String = chars[i + 1..i + 1 + end].iter().collect();
                out.push_str("<code>");
                out.push_str(&escape_html(&code));
                out.push_str("</code>");
                i += end + 2;
                continue;
            }
        }
        // Markdown link [label](url)
        if chars[i] == '[' {
            if let Some(close_bracket) = chars[i + 1..].iter().position(|c| *c == ']') {
                let after_bracket = i + 1 + close_bracket + 1;
                if chars.get(after_bracket) == Some(&'(') {
                    if let Some(close_paren) = chars[after_bracket + 1..].iter().position(|c| *c == ')') {
                        let label: String = chars[i + 1..i + 1 + close_bracket].iter().collect();
                        let raw_href: String =
                            chars[after_bracket + 1..after_bracket + 1 + close_paren]
                                .iter()
                                .collect();
                        let href = rewrite_doc_href(&raw_href);
                        out.push_str(&format!(
                            "<a href=\"{}\">{}</a>",
                            escape_html(&href),
                            render_inline(&label)
                        ));
                        i = after_bracket + 1 + close_paren + 1;
                        continue;
                    }
                }
            }
        }
        // Bold **...**
        if i + 1 < chars.len() && chars[i] == '*' && chars[i + 1] == '*' {
            if let Some(end) = (i + 2..chars.len().saturating_sub(1))
                .find(|&idx| chars[idx] == '*' && chars[idx + 1] == '*')
            {
                let inner: String = chars[i + 2..end].iter().collect();
                out.push_str("<strong>");
                out.push_str(&render_inline(&inner));
                out.push_str("</strong>");
                i = end + 2;
                continue;
            }
        }
        match chars[i] {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            c => out.push(c),
        }
        i += 1;
    }

    out
}

fn rewrite_doc_href(href: &str) -> String {
    if href.ends_with("learn.md") {
        "#learn".to_string()
    } else if href.ends_with("readable-toml-guide.md") {
        "#readable".to_string()
    } else if href.ends_with("toml-spec-reference.md") {
        "#spec".to_string()
    } else if href.ends_with("creating-a-language.md") {
        "#guide".to_string()
    } else if href.ends_with("editor-integration.md") {
        "#editor".to_string()
    } else if href.ends_with("README.md") {
        "#overview".to_string()
    } else {
        href.to_string()
    }
}

fn slugify(s: &str) -> String {
    let mut out = String::new();
    let mut last_dash = false;
    for ch in s.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            last_dash = false;
        } else if !last_dash && !out.is_empty() {
            out.push('-');
            last_dash = true;
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    if out.is_empty() {
        "sec".to_string()
    } else {
        out
    }
}

fn escape_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

fn json_escape(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_else(|_| "\"\"".to_string())
}
