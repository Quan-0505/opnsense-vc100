use std::collections::{HashMap, HashSet};
use std::env;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

struct Config {
    listen: String,
    backend_host: String,
    backend_port: u16,
    token: String,
    live_scope: String,
    exclude_ips: HashSet<String>,
    extra_macs: HashSet<String>,
}

struct LiveTraffic {
    down_kbps: f64,
    up_kbps: f64,
    clients: usize,
    ready: bool,
    last_requested: Option<Instant>,
}

struct HostnamesCache {
    updated_at: Option<Instant>,
    json: String,
}

fn clean_hostname(raw: &str) -> String {
    raw.trim()
        .trim_matches('"')
        .trim_end_matches('.')
        .trim()
        .to_string()
}

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 4);
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {}
            c => out.push(c),
        }
    }
    out
}

fn collect_hostnames_json() -> String {
    let mut macs: HashMap<String, String> = HashMap::new();

    if let Ok(conf) = std::fs::read_to_string("/usr/local/etc/kea/kea-dhcp4.conf") {
        for block in conf.split('{') {
            let chunk = block.split('}').next().unwrap_or(block);
            if let (Some(hw), Some(hn)) = (
                extract_json_str_field(chunk, "hw-address"),
                extract_json_str_field(chunk, "hostname"),
            ) {
                let mac = hw.trim().to_ascii_lowercase();
                let name = clean_hostname(&hn);
                if mac.len() == 17 && !name.is_empty() && name != "*" {
                    macs.insert(mac, name);
                }
            }
        }
    }

    if let Ok(csv) = std::fs::read_to_string("/var/db/kea/kea-leases4.csv") {
        for ln in csv.lines().skip(1) {
            let cols: Vec<&str> = ln.split(',').collect();
            if cols.len() >= 10 {
                let mac = cols[1].trim().to_ascii_lowercase();
                let name = clean_hostname(cols[8]);
                let state = cols[9].trim();
                if mac.len() == 17 && !name.is_empty() && name != "*" {
                    if state == "0" || !macs.contains_key(&mac) {
                        macs.insert(mac, name);
                    }
                }
            }
        }
    }

    if let Ok(dnsmasq) = std::fs::read_to_string("/var/db/dnsmasq.leases") {
        for ln in dnsmasq.lines() {
            let cols: Vec<&str> = ln.split_whitespace().collect();
            if cols.len() >= 4 {
                let mac = cols[1].trim().to_ascii_lowercase();
                let name = clean_hostname(cols[3]);
                if mac.len() == 17 && !name.is_empty() && name != "*" {
                    macs.entry(mac).or_insert(name);
                }
            }
        }
    }

    if let Ok(isc) = std::fs::read_to_string("/var/dhcpd/var/db/dhcpd.leases") {
        let mut cur_mac = String::new();
        let mut cur_name = String::new();
        for raw in isc.lines() {
            let ln = raw.trim();
            if ln.starts_with("lease ") {
                cur_mac.clear();
                cur_name.clear();
            } else if let Some(rest) = ln.strip_prefix("hardware ethernet ") {
                cur_mac = rest.trim_end_matches(';').trim().to_ascii_lowercase();
            } else if let Some(rest) = ln.strip_prefix("client-hostname ") {
                cur_name = clean_hostname(rest.trim_end_matches(';'));
            } else if ln == "}" {
                if cur_mac.len() == 17 && !cur_name.is_empty() && cur_name != "*" {
                    macs.entry(cur_mac.clone()).or_insert_with(|| cur_name.clone());
                }
                cur_mac.clear();
                cur_name.clear();
            }
        }
    }

    let mut prefix_sets: HashMap<String, HashSet<String>> = HashMap::new();
    for (mac, name) in &macs {
        if let Some(p5) = mac_prefix5(mac) {
            prefix_sets.entry(p5).or_default().insert(name.clone());
        }
    }

    let mut out = String::with_capacity(macs.len() * 48 + 64);
    out.push_str("{\"macs\":{");
    let mut first = true;
    for (mac, name) in &macs {
        if !first {
            out.push(',');
        }
        first = false;
        out.push('"');
        out.push_str(&json_escape(mac));
        out.push_str("\":\"");
        out.push_str(&json_escape(name));
        out.push('"');
    }
    out.push_str("},\"prefix5\":{");
    first = true;
    for (p5, names) in &prefix_sets {
        if names.len() == 1 {
            if let Some(name) = names.iter().next() {
                if !first {
                    out.push(',');
                }
                first = false;
                out.push('"');
                out.push_str(&json_escape(p5.trim_end_matches(':')));
                out.push_str("\":\"");
                out.push_str(&json_escape(name));
                out.push('"');
            }
        }
    }
    out.push_str("}}");
    out
}

fn get_hostnames_json(cache: &Arc<Mutex<HostnamesCache>>) -> String {
    let mut g = cache.lock().unwrap();
    let fresh = g
        .updated_at
        .map(|t| t.elapsed() < Duration::from_secs(10))
        .unwrap_or(false);
    if !fresh {
        g.json = collect_hostnames_json();
        g.updated_at = Some(Instant::now());
    }
    g.json.clone()
}

fn load_config() -> Config {
    let listen = env::var("VC100_UI_LISTEN").unwrap_or_else(|_| "127.0.0.1:36435".to_string());
    let backend_host = env::var("VC100_BACKEND_HOST").unwrap_or_else(|_| "127.0.0.1".to_string());
    let backend_port = env::var("VC100_BACKEND_PORT")
        .ok()
        .and_then(|s| s.parse::<u16>().ok())
        .unwrap_or(36431);
    let token = env::var("AC_ADMIN_TOKEN").unwrap_or_default();
    let live_scope = env::var("VC100_LIVE_SCOPE").unwrap_or_else(|_| "wifi".to_string());
    let exclude_ips = env::var("VC100_EXCLUDE_IPS")
        .unwrap_or_default()
        .split(',')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    let extra_macs = env::var("VC100_EXTRA_MACS")
        .unwrap_or_default()
        .split(',')
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .collect();
    Config {
        listen,
        backend_host,
        backend_port,
        token,
        live_scope,
        exclude_ips,
        extra_macs,
    }
}

fn send_simple(mut stream: &TcpStream, status: &str, ctype: &str, body: &[u8]) {
    let hdr = format!(
        "HTTP/1.1 {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nCache-Control: no-cache\r\nConnection: close\r\n\r\n",
        status,
        ctype,
        body.len()
    );
    let _ = stream.write_all(hdr.as_bytes());
    let _ = stream.write_all(body);
    let _ = stream.flush();
}

fn fetch_backend_get(cfg: &Config, path: &str, auth: bool) -> Option<String> {
    let addr = format!("{}:{}", cfg.backend_host, cfg.backend_port);
    let mut s = TcpStream::connect(&addr).ok()?;
    let _ = s.set_read_timeout(Some(Duration::from_secs(5)));
    let mut req = format!("GET {} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\n", path, addr);
    if auth && !cfg.token.is_empty() {
        req.push_str(&format!("Authorization: Bearer {}\r\n", cfg.token));
    }
    req.push_str("\r\n");
    s.write_all(req.as_bytes()).ok()?;
    let mut raw = Vec::new();
    let _ = s.read_to_end(&mut raw);
    let text = String::from_utf8_lossy(&raw);
    let idx = text.find("\r\n\r\n")?;
    Some(text[idx + 4..].to_string())
}

fn extract_json_str_field(chunk: &str, field: &str) -> Option<String> {
    let pat = format!("\"{}\"", field);
    let bytes = chunk.as_bytes();
    let pb = pat.as_bytes();
    let mut i = 0;
    while i + pb.len() < bytes.len() {
        if &bytes[i..i + pb.len()] == pb {
            let mut j = i + pb.len();
            while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                j += 1;
            }
            if j < bytes.len() && bytes[j] == b':' {
                j += 1;
                while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                    j += 1;
                }
                if j < bytes.len() && bytes[j] == b'"' {
                    let start = j + 1;
                    let mut end = start;
                    while end < bytes.len() && bytes[end] != b'"' {
                        end += 1;
                    }
                    if end > start {
                        if let Ok(val) = std::str::from_utf8(&bytes[start..end]) {
                            return Some(val.to_string());
                        }
                    }
                }
            }
        }
        i += 1;
    }
    None
}

fn mac_prefix5(mac: &str) -> Option<String> {
    let mut colons = 0;
    for (idx, b) in mac.bytes().enumerate() {
        if b == b':' {
            colons += 1;
            if colons == 5 {
                return Some(mac[..=idx].to_ascii_lowercase());
            }
        }
    }
    None
}

fn extract_wifi_ips(json: &str, cfg: &Config) -> HashSet<String> {
    let mut ips = HashSet::new();
    let mut exact_macs = cfg.extra_macs.clone();
    let mut missing_prefix5 = HashSet::new();
    let lan_all = cfg.live_scope.eq_ignore_ascii_case("lan");

    for obj in json.split('{').skip(1) {
        let obj = obj.split('}').next().unwrap_or(obj);
        let mac = extract_json_str_field(obj, "mac").map(|m| m.to_ascii_lowercase());
        let ip = extract_json_str_field(obj, "ip");
        if let Some(ref m) = mac {
            if m.len() == 17 {
                exact_macs.insert(m.clone());
                if ip.is_none() {
                    if let Some(p5) = mac_prefix5(m) {
                        missing_prefix5.insert(p5);
                    }
                }
            }
        }
        if let Some(ip_str) = ip {
            if !ip_str.is_empty() && !ip_str.contains(' ') && !cfg.exclude_ips.contains(&ip_str) {
                ips.insert(ip_str);
            }
        }
    }

    if let Ok(out) = Command::new("/usr/sbin/arp").arg("-an").output() {
        if out.status.success() {
            let text = String::from_utf8_lossy(&out.stdout);
            for ln in text.lines() {
                if ln.contains("(incomplete)") {
                    continue;
                }
                if let (Some(l1), Some(l2)) = (ln.find('('), ln.find(')')) {
                    if l2 > l1 + 1 {
                        let ip = &ln[l1 + 1..l2];
                        if cfg.exclude_ips.contains(ip) {
                            continue;
                        }
                        if lan_all && ln.contains(" on mce0 ") {
                            ips.insert(ip.to_string());
                            continue;
                        }
                        if let Some(at_pos) = ln.find(" at ") {
                            let mac = ln[at_pos + 4..]
                                .split_whitespace()
                                .next()
                                .unwrap_or("")
                                .to_ascii_lowercase();
                            let matched = exact_macs.contains(&mac)
                                || mac_prefix5(&mac)
                                    .map(|p| missing_prefix5.contains(&p))
                                    .unwrap_or(false);
                            if matched {
                                ips.insert(ip.to_string());
                            }
                        }
                    }
                }
            }
        }
    }

    if let Ok(out) = Command::new("/usr/sbin/ndp").arg("-an").output() {
        if out.status.success() {
            let text = String::from_utf8_lossy(&out.stdout);
            for ln in text.lines() {
                let mut it = ln.split_whitespace();
                let Some(raw_ip) = it.next() else { continue };
                let Some(raw_mac) = it.next() else { continue };
                let ip = raw_ip.split('%').next().unwrap_or(raw_ip);
                if ip.starts_with("fe80:") || !ip.contains(':') || cfg.exclude_ips.contains(ip) {
                    continue;
                }
                if lan_all && ln.contains(" mce0 ") {
                    ips.insert(ip.to_string());
                    continue;
                }
                let mac = raw_mac.to_ascii_lowercase();
                let matched = exact_macs.contains(&mac)
                    || mac_prefix5(&mac)
                        .map(|p| missing_prefix5.contains(&p))
                        .unwrap_or(false);
                if matched {
                    ips.insert(ip.to_string());
                }
            }
        }
    }

    ips
}

fn strip_port(addr: &str) -> &str {
    if let Some(rest) = addr.strip_prefix('[') {
        if let Some(pos) = rest.find(']') {
            return &rest[..pos];
        }
    }
    if let Some(pos) = addr.rfind(':') {
        let host = &addr[..pos];
        if !host.contains(':') || addr.matches(':').count() == 1 {
            return host;
        }
    }
    addr
}

fn parse_age_secs(detail: &str) -> u64 {
    let Some(pos) = detail.find("age ") else {
        return 999;
    };
    let rest = &detail[pos + 4..];
    let token = rest.split(',').next().unwrap_or("").trim();
    let mut parts = token.split(':');
    let h = parts.next().and_then(|s| s.parse::<u64>().ok()).unwrap_or(99);
    let m = parts.next().and_then(|s| s.parse::<u64>().ok()).unwrap_or(99);
    let s = parts.next().and_then(|s| s.parse::<u64>().ok()).unwrap_or(99);
    h * 3600 + m * 60 + s
}

fn parse_bytes_pair(detail: &str) -> Option<(u64, u64)> {
    let bpos = detail.find(" bytes")?;
    let prefix = &detail[..bpos];
    let pair = prefix.rsplit([',', ' ']).next()?;
    let (a, b) = pair.split_once(':')?;
    Some((a.parse::<u64>().ok()?, b.parse::<u64>().ok()?))
}

fn sample_pf_states(wifi_ips: &HashSet<String>) -> Option<HashMap<String, (u64, u64, u64)>> {
    let output = Command::new("/sbin/pfctl").args(["-ss", "-v"]).output().ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let mut map: HashMap<String, (u64, u64, u64)> = HashMap::new();
    let mut cur_key: Option<(String, bool)> = None; // (state_key, b1_is_up)

    for line in text.lines() {
        if !line.starts_with(' ') {
            cur_key = None;
            if line.contains('(') {
                continue;
            }
            let mut it = line.split_whitespace();
            let _iface = match it.next() {
                Some(v) => v,
                None => continue,
            };
            let proto = match it.next() {
                Some(v) => v,
                None => continue,
            };
            let left = match it.next() {
                Some(v) => v,
                None => continue,
            };
            let dir = match it.next() {
                Some(v) => v,
                None => continue,
            };
            let right = match it.next() {
                Some(v) => v,
                None => continue,
            };

            let left_ip = strip_port(left);
            let right_ip = strip_port(right);
            let left_wifi = wifi_ips.contains(left_ip);
            let right_wifi = wifi_ips.contains(right_ip);
            if !left_wifi && !right_wifi {
                continue;
            }

            let b1_is_up = match dir {
                "<-" => {
                    if right_wifi {
                        true
                    } else {
                        false
                    }
                }
                "->" => {
                    if right_wifi && !left_wifi {
                        false
                    } else {
                        continue;
                    }
                }
                _ => continue,
            };

            let key = format!("{}|{}|{}|{}", proto, left, dir, right);
            cur_key = Some((key, b1_is_up));
        } else if let Some((ref key, b1_is_up)) = cur_key {
            if let Some((b1, b2)) = parse_bytes_pair(line) {
                let age = parse_age_secs(line);
                let (up_b, down_b) = if b1_is_up { (b1, b2) } else { (b2, b1) };
                let entry = map.entry(key.clone()).or_insert((0, 0, age));
                entry.0 = entry.0.saturating_add(up_b);
                entry.1 = entry.1.saturating_add(down_b);
                if age < entry.2 {
                    entry.2 = age;
                }
                cur_key = None;
            }
        }
    }
    Some(map)
}

fn spawn_sampler(cfg: Arc<Config>, live: Arc<Mutex<LiveTraffic>>) {
    thread::spawn(move || {
        let mut wifi_ips: HashSet<String> = HashSet::new();
        let mut last_clients_fetch = Instant::now() - Duration::from_secs(60);
        let mut prev: HashMap<String, (u64, u64)> = HashMap::new();
        let mut prev_at: Option<Instant> = None;

        loop {
            let active = {
                let g = live.lock().unwrap();
                match g.last_requested {
                    Some(t) => t.elapsed() < Duration::from_secs(15),
                    None => false,
                }
            };

            if !active {
                prev.clear();
                prev_at = None;
                thread::sleep(Duration::from_millis(500));
                continue;
            }

            let tick_start = Instant::now();
            if last_clients_fetch.elapsed() >= Duration::from_secs(5) || wifi_ips.is_empty() {
                if let Some(body) = fetch_backend_get(&cfg, "/api/v1/clients", true) {
                    wifi_ips = extract_wifi_ips(&body, &cfg);
                    last_clients_fetch = Instant::now();
                }
            }

            if let Some(cur) = sample_pf_states(&wifi_ips) {
                let now = Instant::now();
                if let Some(pa) = prev_at {
                    let dt = now.duration_since(pa).as_secs_f64().max(0.2);
                    let mut delta_up: u64 = 0;
                    let mut delta_down: u64 = 0;
                    for (k, &(u, d, age)) in &cur {
                        if let Some(&(pu, pd)) = prev.get(k) {
                            if u >= pu {
                                delta_up = delta_up.saturating_add(u - pu);
                            }
                            if d >= pd {
                                delta_down = delta_down.saturating_add(d - pd);
                            }
                        } else if age <= 2 {
                            delta_up = delta_up.saturating_add(u);
                            delta_down = delta_down.saturating_add(d);
                        }
                    }
                    let mut g = live.lock().unwrap();
                    g.down_kbps = (delta_down as f64) * 8.0 / 1000.0 / dt;
                    g.up_kbps = (delta_up as f64) * 8.0 / 1000.0 / dt;
                    g.clients = wifi_ips.len();
                    g.ready = true;
                } else {
                    let mut g = live.lock().unwrap();
                    g.clients = wifi_ips.len();
                }
                prev = cur.into_iter().map(|(k, (u, d, _))| (k, (u, d))).collect();
                prev_at = Some(now);
            }

            let spent = tick_start.elapsed();
            if spent < Duration::from_secs(1) {
                thread::sleep(Duration::from_secs(1) - spent);
            }
        }
    });
}

fn render_embedded_html(cfg: &Config, csrf: &str) -> Result<String, &'static str> {
    let mut html = fetch_backend_get(cfg, "/", false).ok_or("backend unreachable")?;
    html = html.replace("src=\"/assets/", "src=\"/ui/vc100/proxy/assets?f=");
    html = html.replace("href=\"/assets/", "href=\"/ui/vc100/proxy/assets?f=");

    let safe_csrf = csrf
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('<', "")
        .replace('>', "");

    let inject = format!(
        r#"<style>
.side, aside.side, .top {{ display: none !important; }}
.shell {{ background: var(--bg) !important; grid-template-columns: minmax(0, 1fr) !important; }}
.main {{ max-width: 100% !important; padding: 14px 18px 36px !important; margin: 0 !important; }}
@media (max-width: 767px) {{
  .main {{ padding: 10px 8px 28px !important; }}
}}
@media (max-width: 600px) {{
  .say-switch {{ flex-wrap: wrap !important; gap: 8px !important; }}
  .say-switch > .say-text {{ flex: 1 1 100% !important; min-width: 100% !important; }}
  div:has(> .map-cards) svg:not(.icon),
  div:has(> div > .map-cards) svg:not(.icon) {{
    width: 100% !important;
    height: auto !important;
    display: block;
  }}
}}
html, body, #root {{
  font-family: "Microsoft YaHei UI", "Microsoft YaHei", "PingFang SC", -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif !important;
  -webkit-font-smoothing: subpixel-antialiased !important;
  -moz-osx-font-smoothing: auto !important;
}}
</style>
<script>
(function() {{
  try {{ history.replaceState(null, '', '/'); }} catch (e) {{}}
  try {{ if (!localStorage.getItem('overview-aps')) localStorage.setItem('overview-aps', '"map"'); }} catch (e) {{}}
  if (window.ResizeObserver) {{
    var OrigRO = window.ResizeObserver;
    window.ResizeObserver = function(cb) {{
      return new OrigRO(function(entries, obs) {{
        if (window.innerWidth < 580) {{
          var mapped = entries.map(function(e) {{
            if (e.target && e.target.querySelector && e.target.querySelector('.map-cards') && e.contentRect && e.contentRect.width > 0 && e.contentRect.width < 580) {{
              var r = e.contentRect;
              return {{
                target: e.target,
                contentRect: {{ x: r.x, y: r.y, top: r.top, left: r.left, bottom: r.bottom, right: r.left + 580, width: 580, height: r.height }},
                borderBoxSize: e.borderBoxSize,
                contentBoxSize: e.contentBoxSize,
                devicePixelContentBoxSize: e.devicePixelContentBoxSize
              }};
            }}
            return e;
          }});
          return cb(mapped, obs);
        }}
        return cb(entries, obs);
      }});
    }};
    window.ResizeObserver.prototype = OrigRO.prototype;
  }}
  var PREFIX = '/ui/vc100/proxy';
  var OPN_CSRF = "{csrf}";
  function rewriteUrl(u) {{
    if (typeof u === 'string') {{
      if (u.indexOf('/api/') === 0) return PREFIX + u;
      if (u.indexOf('/assets/') === 0) return PREFIX + '/assets?f=' + encodeURIComponent(u.slice(8));
    }}
    return u;
  }}
  var origFetch = window.fetch;
  if (origFetch) {{
    window.fetch = function(input, init) {{
      init = init ? Object.assign({{}}, init) : {{}};
      var hdrs = new Headers(init.headers || (input && input.headers) || {{}});
      if (OPN_CSRF) hdrs.set('X-OPN-CSRF', OPN_CSRF);
      init.headers = hdrs;
      if (typeof input === 'string') {{
        input = rewriteUrl(input);
      }} else if (input && typeof input.url === 'string') {{
        try {{
          var u = new URL(input.url, window.location.origin);
          if (u.origin === window.location.origin && (u.pathname.indexOf('/api/') === 0 || u.pathname.indexOf('/assets/') === 0)) {{
            input = new Request(PREFIX + u.pathname + u.search, input);
          }}
        }} catch (e) {{}}
      }}
      return origFetch.call(this, input, init);
    }};
  }}
  var origOpen = XMLHttpRequest.prototype.open;
  var origSend = XMLHttpRequest.prototype.send;
  XMLHttpRequest.prototype.open = function(method, url) {{
    var args = Array.prototype.slice.call(arguments);
    args[1] = rewriteUrl(url);
    this._vcProxy = (typeof args[1] === 'string' && args[1].indexOf(PREFIX + '/api/') === 0);
    return origOpen.apply(this, args);
  }};
  XMLHttpRequest.prototype.send = function() {{
    if (this._vcProxy && OPN_CSRF) {{
      try {{ this.setRequestHeader('X-OPN-CSRF', OPN_CSRF); }} catch (e) {{}}
    }}
    return origSend.apply(this, arguments);
  }};
  var OrigES = window.EventSource;
  if (OrigES) {{
    window.EventSource = function(url, cfg) {{
      return new OrigES(rewriteUrl(url), cfg);
    }};
    window.EventSource.prototype = OrigES.prototype;
  }}
  window.addEventListener('message', function(ev) {{
    if (ev.origin !== window.location.origin || !ev.data || ev.data.type !== 'vc100-nav') return;
    var label = ev.data.label;
    var path = ev.data.path;
    var links = document.querySelectorAll('.side a, nav a');
    for (var i = 0; i < links.length; i++) {{
      var t = (links[i].textContent || '').trim();
      var h = links[i].getAttribute('href') || '';
      if ((path && h === path) || (label && t === label)) {{
        links[i].click();
        return;
      }}
    }}
    if (path) {{
      try {{
        history.pushState(null, '', path);
        window.dispatchEvent(new PopStateEvent('popstate'));
      }} catch (e) {{}}
    }}
  }});
}})();
</script>"#,
        csrf = safe_csrf
    );

    if let Some(pos) = html.find("<head>") {
        html.insert_str(pos + 6, &format!("\n{}\n", inject));
    }
    Ok(html)
}

fn handle_client(
    mut client: TcpStream,
    cfg: Arc<Config>,
    live: Arc<Mutex<LiveTraffic>>,
    hostnames: Arc<Mutex<HostnamesCache>>,
) {
    let _ = client.set_read_timeout(Some(Duration::from_secs(120)));
    let _ = client.set_write_timeout(Some(Duration::from_secs(120)));

    let mut reader = match client.try_clone() {
        Ok(c) => BufReader::new(c),
        Err(_) => return,
    };

    let mut req_line = String::new();
    if reader.read_line(&mut req_line).unwrap_or(0) == 0 {
        return;
    }
    let parts: Vec<&str> = req_line.trim().split_whitespace().collect();
    if parts.len() < 2 {
        send_simple(&client, "400 Bad Request", "text/plain", b"bad request");
        return;
    }
    let method = parts[0].to_string();
    let target = parts[1].to_string();

    let mut content_length: usize = 0;
    let mut content_type = String::new();
    let mut accept = String::new();
    let mut accept_encoding = String::new();
    let mut opn_csrf = String::new();
    let mut config_rev = String::new();
    let mut idemp_key = String::new();

    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).unwrap_or(0) == 0 {
            break;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            break;
        }
        if let Some((k, v)) = trimmed.split_once(':') {
            let kl = k.trim().to_ascii_lowercase();
            let val = v.trim();
            match kl.as_str() {
                "content-length" => content_length = val.parse::<usize>().unwrap_or(0),
                "content-type" => content_type = val.to_string(),
                "accept" => accept = val.to_string(),
                "accept-encoding" => accept_encoding = val.to_string(),
                "x-opn-csrf" => opn_csrf = val.to_string(),
                "config-revision" => config_rev = val.to_string(),
                "idempotency-key" => idemp_key = val.to_string(),
                _ => {}
            }
        }
    }

    const MAX_REQ_BODY_BYTES: usize = 64 * 1024 * 1024;
    if content_length > MAX_REQ_BODY_BYTES {
        send_simple(
            &client,
            "413 Payload Too Large",
            "application/json; charset=utf-8",
            br#"{"error":{"code":"too_large","message":"request body exceeds 64 MiB limit"}}"#,
        );
        return;
    }
    let mut req_body = Vec::new();
    if content_length > 0 {
        req_body.resize(content_length, 0);
        if reader.read_exact(&mut req_body).is_err() {
            send_simple(&client, "400 Bad Request", "text/plain", b"incomplete body");
            return;
        }
    }

    if target == "/health" {
        send_simple(&client, "200 OK", "application/json; charset=utf-8", br#"{"status":"ok"}"#);
        return;
    }

    if target == "/api/v1/hostnames" || target.starts_with("/api/v1/hostnames?") {
        let body = get_hostnames_json(&hostnames);
        send_simple(&client, "200 OK", "application/json; charset=utf-8", body.as_bytes());
        return;
    }

    if target == "/api/v1/live-traffic" || target.starts_with("/api/v1/live-traffic?") {
        let body = {
            let mut g = live.lock().unwrap();
            g.last_requested = Some(Instant::now());
            format!(
                "{{\"down_kbps\":{:.2},\"up_kbps\":{:.2},\"clients\":{},\"ready\":{}}}",
                g.down_kbps,
                g.up_kbps,
                g.clients,
                if g.ready { "true" } else { "false" }
            )
        };
        send_simple(&client, "200 OK", "application/json; charset=utf-8", body.as_bytes());
        return;
    }

    if target == "/app" || target.starts_with("/app?") {
        match render_embedded_html(&cfg, &opn_csrf) {
            Ok(html) => send_simple(&client, "200 OK", "text/html; charset=utf-8", html.as_bytes()),
            Err(_) => send_simple(
                &client,
                "502 Bad Gateway",
                "text/html; charset=utf-8",
                "<!doctype html><html lang=\"zh-CN\"><body style=\"font-family:sans-serif;padding:28px;color:#666;\"><h3>VC100 服务未启动</h3><p>请切到「服务设置」确认服务已启用。</p></body></html>".as_bytes(),
            ),
        }
        return;
    }

    if target.starts_with("/api/") || target.starts_with("/assets/") {
        proxy_to_backend(
            &mut client,
            &cfg,
            &method,
            &target,
            &content_type,
            &accept,
            &accept_encoding,
            &config_rev,
            &idemp_key,
            &req_body,
        );
        return;
    }

    send_simple(&client, "404 Not Found", "text/plain; charset=utf-8", b"not found");
}

#[allow(clippy::too_many_arguments)]
fn proxy_to_backend(
    client: &mut TcpStream,
    cfg: &Config,
    method: &str,
    target: &str,
    content_type: &str,
    accept: &str,
    accept_encoding: &str,
    config_rev: &str,
    idemp_key: &str,
    req_body: &[u8],
) {
    let addr = format!("{}:{}", cfg.backend_host, cfg.backend_port);
    let mut backend = match TcpStream::connect(&addr) {
        Ok(s) => s,
        Err(_) => {
            send_simple(
                client,
                "502 Bad Gateway",
                "application/json; charset=utf-8",
                br#"{"error":{"code":"bad_gateway","message":"VC100 backend unreachable"}}"#,
            );
            return;
        }
    };

    let is_sse = target.contains("/events/stream") || accept.to_ascii_lowercase().contains("text/event-stream");
    if is_sse {
        let _ = backend.set_read_timeout(None);
        let _ = client.set_write_timeout(None);
    } else {
        let _ = backend.set_read_timeout(Some(Duration::from_secs(120)));
        let _ = backend.set_write_timeout(Some(Duration::from_secs(120)));
    }

    let mut req = format!(
        "{} {} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\n",
        method, target, addr
    );
    if target.starts_with("/api/") && !cfg.token.is_empty() {
        req.push_str(&format!("Authorization: Bearer {}\r\n", cfg.token));
    }
    if !content_type.is_empty() {
        req.push_str(&format!("Content-Type: {}\r\n", content_type));
    }
    if !accept.is_empty() {
        req.push_str(&format!("Accept: {}\r\n", accept));
    }
    if target.starts_with("/assets/") && !accept_encoding.is_empty() {
        req.push_str(&format!("Accept-Encoding: {}\r\n", accept_encoding));
    }
    if !config_rev.is_empty() {
        req.push_str(&format!("Config-Revision: {}\r\n", config_rev));
    }
    if !idemp_key.is_empty() {
        req.push_str(&format!("Idempotency-Key: {}\r\n", idemp_key));
    }
    if !req_body.is_empty() {
        req.push_str(&format!("Content-Length: {}\r\n", req_body.len()));
    }
    req.push_str("\r\n");

    if backend.write_all(req.as_bytes()).is_err() || (!req_body.is_empty() && backend.write_all(req_body).is_err()) {
        send_simple(
            client,
            "502 Bad Gateway",
            "application/json; charset=utf-8",
            br#"{"error":{"code":"bad_gateway","message":"failed to write to VC100"}}"#,
        );
        return;
    }
    let _ = backend.flush();

    let mut buf = [0u8; 8192];
    loop {
        match backend.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                if client.write_all(&buf[..n]).is_err() {
                    break;
                }
                if is_sse {
                    let _ = client.flush();
                }
            }
            Err(_) => break,
        }
    }
    let _ = client.flush();
}

fn main() {
    let cfg = Arc::new(load_config());
    let live = Arc::new(Mutex::new(LiveTraffic {
        down_kbps: 0.0,
        up_kbps: 0.0,
        clients: 0,
        ready: false,
        last_requested: None,
    }));
    let hostnames = Arc::new(Mutex::new(HostnamesCache {
        updated_at: None,
        json: String::new(),
    }));
    spawn_sampler(Arc::clone(&cfg), Arc::clone(&live));

    let listener = TcpListener::bind(&cfg.listen).unwrap_or_else(|e| {
        eprintln!("vc100-opn-ui bind {} failed: {}", cfg.listen, e);
        std::process::exit(1);
    });
    eprintln!(
        "vc100-opn-ui started on {} -> {}:{}",
        cfg.listen, cfg.backend_host, cfg.backend_port
    );

    for stream in listener.incoming() {
        if let Ok(client) = stream {
            let cfg_c = Arc::clone(&cfg);
            let live_c = Arc::clone(&live);
            let hostnames_c = Arc::clone(&hostnames);
            thread::spawn(move || handle_client(client, cfg_c, live_c, hostnames_c));
        }
    }
}
