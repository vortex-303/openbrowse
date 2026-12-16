//! Page tools written once on top of the Chrome DevTools Protocol, shared by both browser backends:
//! the isolated Chrome (WebSocket) and the user's Chrome through the extension (`chrome.debugger`).
//!
//! Also here: secret scrubbing (values of password / one-time-code / card fields never leave a tool result),
//! snapshot ids that make old refs fail loudly, and the dev-tool features (viewport, inspect, design audit,
//! design comparison, debugging, performance).
//!
//! Secret masking, snapshot ids and the takeover/sign-in ideas follow CopilotKit OpenDuet's agent-computer (MIT),
//! as ported to agent-desktop.

use super::{CdpClient, ExtensionBrowser, key_info};
use anyhow::{Context, Result, bail};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

/// A page to drive: the isolated browser's tab socket, or a tab in the user's Chrome via the extension.
pub(super) enum Conn<'a> {
    Ws(&'a CdpClient),
    Ext { ext: &'a ExtensionBrowser, tab: i64 },
}

impl Conn<'_> {
    /// One CDP command. The result keeps the WebSocket shape (`{"result": …}`) on both backends.
    pub async fn request(&self, method: &str, params: Value) -> Result<Value> {
        match self {
            Conn::Ws(client) => client.request(method, params).await,
            Conn::Ext { ext, tab } => {
                let result = ext
                    .request(
                        "cdp_send",
                        json!({"tabId": tab, "method": method, "params": params}),
                    )
                    .await
                    .map_err(super::extension_hint)?;
                Ok(json!({ "result": result }))
            }
        }
    }

    pub async fn eval(&self, expression: &str) -> Result<Value> {
        let value = self
            .request(
                "Runtime.evaluate",
                json!({
                    "expression": expression,
                    "returnByValue": true,
                    "awaitPromise": true,
                    "timeout": 10_000,
                }),
            )
            .await?;
        if let Some(details) = value.pointer("/result/exceptionDetails") {
            let text = details
                .pointer("/exception/description")
                .and_then(Value::as_str)
                .or_else(|| details.get("text").and_then(Value::as_str))
                .unwrap_or("page evaluation failed");
            bail!("{}", first_lines(text, 6));
        }
        Ok(value
            .pointer("/result/result/value")
            .cloned()
            .unwrap_or(Value::Null))
    }

    /// Raw CDP events (`{method, params}`) seen on this page, oldest first (bounded to the last 500).
    pub async fn events(&self, clear: bool) -> Result<Vec<Value>> {
        match self {
            Conn::Ws(client) => {
                let mut events = client.events.lock().await;
                let out = events.clone();
                if clear {
                    events.clear();
                }
                Ok(out)
            }
            Conn::Ext { ext, tab } => {
                let value = ext
                    .request("cdp_events", json!({"tabId": tab, "clear": clear}))
                    .await
                    .map_err(super::extension_hint)?;
                Ok(value
                    .get("events")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default())
            }
        }
    }

    async fn wait_ready(&self) {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(15);
        tokio::time::sleep(Duration::from_millis(150)).await;
        while tokio::time::Instant::now() < deadline {
            if let Ok(state) = self.eval("document.readyState").await
                && state.as_str() == Some("complete")
            {
                return;
            }
            tokio::time::sleep(Duration::from_millis(150)).await;
        }
    }
}

/// Where tool files go (screenshots, comparisons) and where relative paths resolve.
pub(super) struct Ctx<'a> {
    pub config_dir: &'a Path,
}

// ---------------------------------------------------------------------------------------------
// Secrets
// ---------------------------------------------------------------------------------------------

pub const MASKED: &str = "[hidden: sensitive field]";

fn secrets() -> &'static Mutex<HashSet<String>> {
    static SECRETS: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    SECRETS.get_or_init(|| Mutex::new(HashSet::new()))
}

pub fn remember_secret(value: &str) {
    let value = value.trim();
    // Shorter values would mangle ordinary numbers and words in every later result.
    if value.chars().count() < 4 {
        return;
    }
    let mut set = secrets().lock().unwrap_or_else(|e| e.into_inner());
    if set.len() > 500 {
        set.clear();
    }
    set.insert(value.to_string());
}

/// Replace every remembered secret in a tool result. Image payloads (`data`) are pixels and stay as they are.
pub fn scrub(value: &mut Value) {
    let set = secrets().lock().unwrap_or_else(|e| e.into_inner());
    if set.is_empty() {
        return;
    }
    scrub_with(value, &set, "");
}

fn scrub_with(value: &mut Value, set: &HashSet<String>, key: &str) {
    match value {
        Value::String(s) if key != "data" => {
            for secret in set {
                if s.contains(secret.as_str()) {
                    *s = s.replace(secret.as_str(), MASKED);
                }
            }
        }
        Value::Array(items) => items.iter_mut().for_each(|v| scrub_with(v, set, "")),
        Value::Object(map) => {
            for (k, v) in map.iter_mut() {
                scrub_with(v, set, k);
            }
        }
        _ => {}
    }
}

/// Sensitive fields: their values are never shown, and they are drawn as dots.
const SENSITIVE: &str = r#"input[type=password],input[autocomplete~="one-time-code"],input[autocomplete~="current-password"],input[autocomplete~="new-password"],input[autocomplete~="cc-number"],input[autocomplete~="cc-csc"],input[name*="otp" i],input[id*="otp" i],[data-openbrowse-secret]"#;

/// Style sensitive fields as dots and collect their values (to scrub them from every result).
const GUARD_JS: &str = r#"(()=>{const sel=__SEL__;try{if(!document.getElementById("openbrowse-secret-style")){const st=document.createElement("style");st.id="openbrowse-secret-style";st.textContent=sel.split(",").filter(s=>s!=="input[type=password]").join(",")+"{-webkit-text-security:disc!important}";(document.head||document.documentElement).appendChild(st)}}catch(e){}const out=[];for(const e of document.querySelectorAll(sel)){if(e.value)out.push(String(e.value))}for(const f of document.querySelectorAll("iframe")){try{for(const e of f.contentDocument.querySelectorAll(sel)){if(e.value)out.push(String(e.value))}}catch(e){}}return out})()"#;

pub(super) async fn guard(conn: &Conn<'_>) {
    let js = GUARD_JS.replace("__SEL__", &json!(SENSITIVE).to_string());
    if let Ok(Value::Array(values)) = conn.eval(&js).await {
        for v in values {
            if let Some(s) = v.as_str() {
                remember_secret(s);
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Snapshot and refs
// ---------------------------------------------------------------------------------------------

/// Visible text, interactive targets and images, each target/image with a ref `<doc>e<n>` (like `k3f9e12`).
/// Refs are stable: an element keeps its ref across snapshots, numbering never restarts on a page, and every page
/// load gets a new random `<doc>` id. So a ref either finds its own element or fails loudly (gone, or another page);
/// it can never land on a different element.
const SNAPSHOT_JS: &str = r#"(()=>{
const SEL=__SEL__;
const vw=innerWidth,vh=innerHeight,dpr=devicePixelRatio||1;
if(!window.__openbrowseDoc){window.__openbrowseDoc=Math.random().toString(36).slice(2,6).padEnd(4,"0");window.__openbrowseN=0}
const DOC=window.__openbrowseDoc;
const refFor=(el)=>{const old=el.getAttribute("data-openbrowse-ref");if(old&&old.startsWith(DOC+"e"))return old;const r=DOC+"e"+(++window.__openbrowseN);el.setAttribute("data-openbrowse-ref",r);return r};
const visible=(el)=>{if(!el)return false;const s=getComputedStyle(el);if(s.display==="none"||s.visibility==="hidden"||s.opacity==="0")return false;const r=el.getBoundingClientRect();return r.width>=1&&r.height>=1&&r.bottom>=0&&r.top<=vh&&r.right>=0&&r.left<=vw};
const box=(r)=>({x:+(r.left/vw).toFixed(4),y:+(r.top/vh).toFixed(4),w:+(r.width/vw).toFixed(4),h:+(r.height/vh).toFixed(4)});
const pixel=(r)=>({x:Math.round(r.left),y:Math.round(r.top),w:Math.round(r.width),h:Math.round(r.height)});
const clean=(t)=>(t||"").replace(/\s+/g," ").trim();
const sensitive=(el)=>{try{return el.matches(SEL)}catch(e){return false}};
const nameOf=(el)=>{
  const aria=clean(el.getAttribute("aria-label"));if(aria)return aria;
  const by=el.getAttribute("aria-labelledby");if(by){const t=clean(by.split(/\s+/).map(id=>document.getElementById(id)?.innerText||"").join(" "));if(t)return t}
  if(el.labels&&el.labels.length){const t=clean(el.labels[0].innerText);if(t)return t}
  const txt=clean(el.innerText);if(txt&&el.tagName!=="SELECT"&&el.tagName!=="TEXTAREA")return txt.slice(0,160);
  return clean(el.placeholder)||clean(el.alt)||clean(el.title)||clean(el.getAttribute("name"))||"";
};
const budgets={texts:{max:8000,used:0,seen:0,drop:0},targets:{max:12000,used:0,seen:0,drop:0},images:{max:2000,used:0,seen:0,drop:0}};
const take=(arr,item,b)=>{b.seen++;const size=JSON.stringify(item).length+1;
 if(b.used+size>b.max){b.drop++;return false}
 b.used+=size;arr.push(item);return true};
const texts=[];
const walker=document.createTreeWalker(document.body,NodeFilter.SHOW_TEXT);
while(walker.nextNode()&&budgets.texts.seen<300){const nd=walker.currentNode;const t=clean(nd.textContent);if(!t)continue;const e=nd.parentElement;if(!visible(e)||sensitive(e))continue;const r=e.getBoundingClientRect();take(texts,{text:t.slice(0,240),bbox:box(r),pixel_bbox:pixel(r)},budgets.texts)}
const targets=[];
const selector="a[href],button,input:not([type=hidden]),select,textarea,summary,[role=button],[role=link],[role=tab],[role=menuitem],[role=checkbox],[role=radio],[role=switch],[role=combobox],[role=option],[contenteditable=true],[tabindex]:not([tabindex='-1'])";
for(const el of document.querySelectorAll(selector)){
  if(budgets.targets.seen>=200)break;
  if(!visible(el))continue;
  const label=nameOf(el)||(el.tagName.toLowerCase()+(el.type?"["+el.type+"]":""));
  const r=el.getBoundingClientRect();const ref=refFor(el);
  const t={ref,tag:el.tagName.toLowerCase(),role:el.getAttribute("role")||(el.type&&el.tagName==="INPUT"?el.type:el.tagName.toLowerCase()),label:label.slice(0,200),bbox:box(r),pixel_bbox:pixel(r)};
  if("value" in el&&el.tagName!=="BUTTON"&&el.value!==undefined&&el.value!==""){t.value=sensitive(el)?__MASK__:String(el.value).slice(0,200)}
  if(el.disabled)t.disabled=true;if(el.checked)t.checked=true;
  take(targets,t,budgets.targets);
}
const images=[];
for(const el of document.querySelectorAll("img,picture,svg,[role=img],canvas,video")){
  if(budgets.images.seen>=60)break;if(!visible(el))continue;
  if(el.tagName.toLowerCase()==="svg"&&el.closest("button,a,[role=button]"))continue;
  const label=clean(el.getAttribute("aria-label")||el.getAttribute("alt")||el.getAttribute("title"));
  const src=el.currentSrc||el.src||el.getAttribute("href")||"";
  if(!label&&!src&&el.tagName!=="CANVAS"&&el.tagName!=="VIDEO")continue;
  const r=el.getBoundingClientRect();const ref=refFor(el);
  take(images,{ref,tag:el.tagName.toLowerCase(),role:el.getAttribute("role")||"img",label,src:String(src).slice(0,240),bbox:box(r),pixel_bbox:pixel(r)},budgets.images);
}
return {page_id:DOC,title:document.title,url:location.href,viewport:{width:vw,height:vh,dpr},texts,targets,images,omitted:{texts:budgets.texts.drop,targets:budgets.targets.drop,images:budgets.images.drop}};
})()"#;

pub(super) async fn page_snapshot(conn: &Conn<'_>) -> Result<Value> {
    guard(conn).await;
    let js = SNAPSHOT_JS
        .replace("__SEL__", &json!(SENSITIVE).to_string())
        .replace("__MASK__", &json!(MASKED).to_string());
    conn.eval(&js).await
}

/// Resolve `ref` (checked against the page's current snapshot) or `selector` to an element, then run `body`
/// with `e` bound to it. `body` returns an object; errors come back as `{error}`.
fn with_element(args: &Value, body: &str) -> Result<String> {
    let reference = args.get("ref").and_then(Value::as_str);
    let selector = args.get("selector").and_then(Value::as_str);
    if reference.is_none() && selector.is_none() {
        bail!("needs ref (from page_snapshot) or selector");
    }
    Ok(format!(
        r#"(()=>{{const ref={ref},sel={sel};let e=null;
if(ref){{const m=/^([a-z0-9]{{4}})e\d+$/.exec(ref);if(!m)return {{error:"ref "+ref+" is not a page_snapshot ref (like k3f9e12)"}};
if(window.__openbrowseDoc!==m[1])return {{error:"ref "+ref+" is from another page load (the page navigated or reloaded); take a fresh page_snapshot"}};
e=document.querySelector('[data-openbrowse-ref="'+ref+'"]');if(!e||!e.isConnected)return {{error:"ref "+ref+" is gone from the page (the element was removed); take a fresh page_snapshot"}}}}
else{{try{{e=document.querySelector(sel)}}catch(x){{return {{error:"bad selector: "+x.message}}}};if(!e)return {{error:"no element matches "+sel}}}}
{body}}})()"#,
        ref = json!(reference),
        sel = json!(selector),
    ))
}

async fn element_call(conn: &Conn<'_>, args: &Value, body: &str) -> Result<Value> {
    let value = conn.eval(&with_element(args, body)?).await?;
    if let Some(error) = value.get("error").and_then(Value::as_str) {
        bail!("{error}");
    }
    Ok(value)
}

const DESCRIBE_JS: &str = r##"const describe=(x)=>x?(x.tagName.toLowerCase()+(x.id?"#"+x.id:"")+(x.className&&typeof x.className==="string"?"."+x.className.trim().split(/\s+/).slice(0,2).join("."):"")):"nothing";"##;

// ---------------------------------------------------------------------------------------------
// "OpenBrowse is working" overlay: glowing border, agent cursor, status pill
// ---------------------------------------------------------------------------------------------
//
// One fixed, pointer-events:none host on <html> (outside <body>, so text readers and audits never walk it) with a
// closed shadow root (page CSS can't restyle it). Hit tests ignore it; captures hide it. Purely visual: every
// overlay call ignores errors.

static OVERLAY_ON: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

/// On unless `PARITY_BROWSER_OVERLAY=0` or `~/.openbrowse/browser/overlay` says off.
pub fn overlay_enabled(config_dir: &Path) -> bool {
    if let Ok(v) = std::fs::read_to_string(config_dir.join("browser").join("overlay")) {
        return !matches!(v.trim(), "off" | "0" | "false");
    }
    match crate::config::var("BROWSER_OVERLAY") {
        Some(v) => !matches!(
            v.trim().to_ascii_lowercase().as_str(),
            "0" | "off" | "false"
        ),
        None => true,
    }
}

const OVERLAY_JS: &str = r##"(()=>{if(window.__openbrowseOverlay&&window.__openbrowseOverlay.host&&window.__openbrowseOverlay.host.isConnected)return true;
const host=document.createElement("div");host.id="openbrowse-agent-overlay";host.setAttribute("aria-hidden","true");
host.style.cssText="position:fixed;inset:0;pointer-events:none;z-index:2147483647;display:block;contain:strict;";
const root=host.attachShadow({mode:"closed"});
const reduce=matchMedia("(prefers-reduced-motion: reduce)").matches;
root.innerHTML=`<style>
:host{all:initial}
.frame{position:fixed;inset:0;pointer-events:none;opacity:0;transition:opacity .35s ease;border-radius:6px;
 box-shadow:inset 0 0 0 2px rgba(255,122,26,.85),inset 0 0 22px 6px rgba(255,122,26,.35),inset 0 0 60px 10px rgba(255,90,140,.12)}
.frame.focus{opacity:1;box-shadow:inset 0 0 0 2px rgba(255,122,26,.45),inset 0 0 16px 3px rgba(255,122,26,.14)}
.frame.on{opacity:1;animation:${reduce?"none":"breathe 2.4s ease-in-out infinite"}}
.frame.pinned{opacity:1;animation:none;box-shadow:inset 0 0 0 3px var(--ob-pin,#8b5cf6),inset 0 0 26px 6px color-mix(in srgb,var(--ob-pin,#8b5cf6) 45%,transparent),inset 0 0 70px 12px color-mix(in srgb,var(--ob-pin,#8b5cf6) 16%,transparent)}
@keyframes breathe{50%{box-shadow:inset 0 0 0 2px rgba(255,140,40,1),inset 0 0 30px 9px rgba(255,122,26,.45),inset 0 0 80px 14px rgba(255,90,140,.18)}}
.pill{position:fixed;top:10px;left:50%;transform:translate(-50%,-8px);opacity:0;transition:opacity .25s,transform .25s;
 font:600 12px/1 -apple-system,BlinkMacSystemFont,"Segoe UI",Inter,sans-serif;color:#1d0f02;background:linear-gradient(90deg,#ffb15c,#ff7a1a);
 padding:6px 12px 6px 10px;border-radius:999px;box-shadow:0 4px 18px rgba(255,122,26,.45);white-space:nowrap;max-width:70vw;overflow:hidden;text-overflow:ellipsis}
.pill.on{opacity:1;transform:translate(-50%,0)}
.pill.dim{opacity:.55}.pill.dim i{animation:none;opacity:.5}
.pill i{display:inline-block;width:7px;height:7px;border-radius:50%;background:#1d0f02;margin-right:7px;vertical-align:1px;animation:${reduce?"none":"blink 1s infinite"}}
.pill.pin{background:linear-gradient(90deg,var(--ob-pin,#8b5cf6),color-mix(in srgb,var(--ob-pin,#8b5cf6) 70%,black));color:#f6f3ff;box-shadow:0 4px 18px color-mix(in srgb,var(--ob-pin,#8b5cf6) 50%,transparent)}
.pill.pin i{background:#f6f3ff;animation:none}
.bar{position:fixed;top:0;left:0;right:0;height:3px;opacity:0;transition:opacity .25s;background:linear-gradient(90deg,color-mix(in srgb,var(--ob-pin,#8b5cf6) 65%,white),var(--ob-pin,#8b5cf6),color-mix(in srgb,var(--ob-pin,#8b5cf6) 65%,white));box-shadow:0 1px 10px color-mix(in srgb,var(--ob-pin,#8b5cf6) 65%,transparent)}
.bar.on{opacity:1}
@keyframes blink{50%{opacity:.25}}
.cur{position:fixed;left:0;top:0;width:22px;height:26px;opacity:0;transform:translate(-100px,-100px);
 transition:${reduce?"opacity .2s":"transform .3s cubic-bezier(.2,.8,.2,1),opacity .3s"};filter:drop-shadow(0 2px 4px rgba(0,0,0,.35))}
.cur.on{opacity:1}.cur.dim{opacity:.45}
.tag{position:absolute;left:18px;top:20px;font:600 10.5px/1 -apple-system,BlinkMacSystemFont,Inter,sans-serif;color:#fff;background:#ff7a1a;
 padding:3px 6px;border-radius:5px;white-space:nowrap}
.fx{position:fixed;left:0;top:0;width:36px;height:36px;margin:-18px 0 0 -18px;border-radius:50%;border:2px solid #ff7a1a;
 animation:ripple .6s ease-out forwards;pointer-events:none}
@keyframes ripple{from{transform:var(--p) scale(.3);opacity:1}to{transform:var(--p) scale(1.5);opacity:0}}
.chev{position:fixed;left:0;top:0;font:700 16px/1 sans-serif;color:#ff7a1a;animation:fade .6s ease-out forwards}
@keyframes fade{from{opacity:1}to{opacity:0}}
</style>
<div class=frame></div><div class=bar></div><div class=pill><i></i><span></span></div>
<div class=cur><svg width=22 height=26 viewBox="0 0 22 26"><path d="M2 1.5 L2 20.5 L7.2 15.6 L10.6 23.6 L14 22.1 L10.7 14.3 L17.6 14.3 Z" fill="#ff7a1a" stroke="#fff" stroke-width="1.6" stroke-linejoin="round"/></svg><span class=tag>OpenBrowse</span></div>`;
document.documentElement.appendChild(host);
const frame=root.querySelector(".frame"),bar=root.querySelector(".bar"),pill=root.querySelector(".pill"),label=root.querySelector(".pill span"),cur=root.querySelector(".cur");
let x=-100,y=-100,t1=0,t2=0,pinLabel="📌 OpenBrowse is pinned to this tab";
const idle=()=>{clearTimeout(t1);clearTimeout(t2);t1=setTimeout(()=>{if(api.pinnedFlag){frame.classList.remove("on");pill.classList.remove("dim");label.textContent=pinLabel;return}frame.classList.remove("on");pill.classList.add("dim");label.textContent="OpenBrowse focused";cur.classList.add("dim")},4000);t2=setTimeout(()=>cur.classList.remove("on","dim"),10000)};
const fx=(cls,px,py,text)=>{const d=document.createElement("div");d.className=cls;if(text)d.textContent=text;d.style.setProperty("--p",`translate(${px}px,${py}px)`);d.style.transform=`translate(${px}px,${py}px)`;root.appendChild(d);setTimeout(()=>d.remove(),700)};
const api={host,
 show(text){frame.classList.add("on","focus");pill.classList.add("on");pill.classList.remove("dim");label.textContent=(api.pinnedFlag?"📌 OpenBrowse is working on the pinned tab":"OpenBrowse is working")+(text?" · "+text:"");if(x>-100){cur.classList.add("on");cur.classList.remove("dim")}idle()},
 markFocus(){frame.classList.add("focus");pill.classList.add("on","dim");label.textContent="OpenBrowse focused"},
 pin(c,t,n){api.pinnedFlag=true;clearTimeout(t1);clearTimeout(t2);frame.classList.add("pinned","focus");bar.classList.add("on");pill.classList.add("on","pin");pill.classList.remove("dim");if(c){root.style.setProperty("--ob-pin",c)}else{root.style.removeProperty("--ob-pin")}pinLabel="📌 OpenBrowse is pinned to "+(t||"the group")+(n!=null?" (#"+n+")":"");label.textContent=pinLabel},
 unpin(){api.pinnedFlag=false;frame.classList.remove("pinned");bar.classList.remove("on");pill.classList.remove("pin");api.markFocus()},
 moveTo(px,py){x=px;y=py;cur.classList.add("on");cur.classList.remove("dim");cur.style.transform=`translate(${px-2}px,${py-1}px)`;idle()},
 click(px,py){api.moveTo(px,py);setTimeout(()=>fx("fx",px,py),reduce?0:280)},
 type(px,py){if(px!=null)api.moveTo(px,py);fx("chev",x+14,y-14,"⌨")},
 scroll(px,py,dy){api.moveTo(px,py);fx("chev",px+16,py,dy<0?"▲":"▼")},
 key(){if(x>-100)fx("fx",x,y)},
 capture(hidden){host.style.visibility=hidden?"hidden":"visible"},
 hide(){api.pinnedFlag=false;frame.classList.remove("on","focus","pinned");bar.classList.remove("on");pill.classList.remove("on","dim","pin");cur.classList.remove("on","dim")}};
window.__openbrowseOverlay=api;return true})()"##;

/// Run one overlay call (installing the overlay first if the page lost it). Never fails a tool.
pub(super) async fn overlay(conn: &Conn<'_>, call: &str) {
    if !OVERLAY_ON.load(std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    let js = format!(
        "(()=>{{try{{{OVERLAY_JS};window.__openbrowseOverlay.{call};}}catch(e){{}}return 0}})()"
    );
    let _ = conn.eval(&js).await;
}

/// The cursor glides for ~300 ms; wait for it before acting, so the click lands where the cursor is shown.
async fn overlay_glide() {
    if OVERLAY_ON.load(std::sync::atomic::Ordering::Relaxed) {
        tokio::time::sleep(Duration::from_millis(280)).await;
    }
}

fn overlay_label(name: &str, args: &Value) -> String {
    let what = |k: &str| args.get(k).and_then(Value::as_str).map(|s| cap_text(s, 40));
    match name {
        "navigate" => format!("opening {}", what("url").unwrap_or_default()),
        "click" => "clicking".into(),
        "type" => "typing".into(),
        "form_input" => "filling a field".into(),
        "scroll" | "scroll_to" => "scrolling".into(),
        "key" => format!("pressing {}", what("key").unwrap_or_default()),
        "screenshot" => "taking a screenshot".into(),
        "compare" => "comparing with the design".into(),
        "design_audit" => "auditing design values".into(),
        "inspect" => "inspecting an element".into(),
        "viewport" => format!("viewport {}", what("preset").unwrap_or_default()),
        "eval" => "running a script".into(),
        "wait_for" => "waiting".into(),
        "console_messages" => "reading the console".into(),
        "network_requests" | "response_body" => "reading the network".into(),
        "perf" => "measuring performance".into(),
        "read_page" | "page_snapshot" | "find" => "reading the page".into(),
        other => other.replace('_', " "),
    }
}

// ---------------------------------------------------------------------------------------------
// Actions
// ---------------------------------------------------------------------------------------------

async fn mouse_click(conn: &Conn<'_>, x: f64, y: f64, count: u32) -> Result<()> {
    conn.request(
        "Input.dispatchMouseEvent",
        json!({"type":"mouseMoved","x":x,"y":y,"button":"none"}),
    )
    .await?;
    for event in ["mousePressed", "mouseReleased"] {
        conn.request(
            "Input.dispatchMouseEvent",
            json!({"type":event,"x":x,"y":y,"button":"left","buttons":if event=="mousePressed"{1}else{0},"clickCount":count}),
        )
        .await?;
    }
    Ok(())
}

/// Click by ref/selector with a real (trusted) mouse event at the element's centre, or at x,y.
pub(super) async fn click(conn: &Conn<'_>, args: &Value) -> Result<Value> {
    let count = if args.get("double").and_then(Value::as_bool) == Some(true) {
        2
    } else {
        1
    };
    if args.get("ref").is_none() && args.get("selector").is_none() {
        let x = args
            .get("x")
            .and_then(Value::as_f64)
            .context("click needs ref, selector, or x and y")?;
        let y = args.get("y").and_then(Value::as_f64).context("y")?;
        overlay(conn, &format!("click({x},{y})")).await;
        overlay_glide().await;
        mouse_click(conn, x, y, count).await?;
        return Ok(json!({"clicked": true, "x": x, "y": y}));
    }
    let point = element_call(
        conn,
        args,
        &format!(
            r#"{DESCRIBE_JS}e.scrollIntoView({{block:"center",inline:"center",behavior:"instant"}});const r=e.getBoundingClientRect();
const x=r.left+r.width/2,y=r.top+r.height/2;const hit=document.elementFromPoint(x,y);
const ok=hit&&(hit===e||e.contains(hit)||hit.contains(e));
return {{x,y,target:describe(e),covered_by:ok?null:describe(hit),disabled:!!e.disabled}};"#
        ),
    )
    .await?;
    let (x, y) = (
        point.get("x").and_then(Value::as_f64).unwrap_or(0.0),
        point.get("y").and_then(Value::as_f64).unwrap_or(0.0),
    );
    overlay(conn, &format!("click({x},{y})")).await;
    overlay_glide().await;
    if let Some(cover) = point.get("covered_by").and_then(Value::as_str) {
        // Something sits on top (overlay, sticky header): fall back to a DOM click and say so.
        element_call(conn, args, "e.click();return {ok:true};").await?;
        return Ok(
            json!({"clicked": true, "method": "dom", "covered_by": cover,
            "note": "the element's centre is covered; a DOM click was used. Check for an overlay or modal."}),
        );
    }
    mouse_click(conn, x, y, count).await?;
    Ok(
        json!({"clicked": true, "method": "mouse", "target": point.get("target"), "x": x.round(), "y": y.round(),
        "disabled": point.get("disabled")}),
    )
}

/// Type text (trusted input events). With a target, the field is focused and its contents replaced unless
/// `clear` is false. `submit` presses Enter afterwards.
pub(super) async fn type_text(conn: &Conn<'_>, args: &Value) -> Result<Value> {
    let text = args.get("text").and_then(Value::as_str).unwrap_or("");
    let mut sensitive = false;
    if args.get("ref").is_some() || args.get("selector").is_some() {
        let clear = args.get("clear").and_then(Value::as_bool).unwrap_or(true);
        let info = element_call(
            conn,
            args,
            &format!(
                r#"e.scrollIntoView({{block:"center",behavior:"instant"}});e.focus();
if({clear}){{if("select" in e&&typeof e.select==="function"){{e.select()}}else if(e.isContentEditable){{const s=getSelection();const rg=document.createRange();rg.selectNodeContents(e);s.removeAllRanges();s.addRange(rg)}}}}
let sens=false;try{{sens=e.matches({sel})}}catch(x){{}}const rc=e.getBoundingClientRect();return {{focused:document.activeElement===e,sensitive:sens,x:rc.left+Math.min(rc.width/2,40),y:rc.top+rc.height/2}};"#,
                sel = json!(SENSITIVE)
            ),
        )
        .await?;
        sensitive = info.get("sensitive").and_then(Value::as_bool) == Some(true);
        if let (Some(x), Some(y)) = (info["x"].as_f64(), info["y"].as_f64()) {
            overlay(conn, &format!("type({x},{y})")).await;
            overlay_glide().await;
        }
    } else {
        overlay(conn, "type()").await;
    }
    if sensitive {
        remember_secret(text);
    }
    conn.request("Input.insertText", json!({"text": text}))
        .await?;
    if args.get("submit").and_then(Value::as_bool) == Some(true) {
        key(conn, "Enter").await?;
    }
    // The text itself is never echoed: a typed value is where passwords and card numbers live.
    Ok(
        json!({"typed": text.chars().count(), "submitted": args.get("submit").and_then(Value::as_bool).unwrap_or(false)}),
    )
}

/// One field's fill script (shared by form_input and fill_form): sets the value with the
/// framework-friendly setter, fires input/change, reports whether the field is sensitive.
fn field_body(value: &Value) -> String {
    format!(
        r#"const v={v};let sens=false;try{{sens=e.matches({sel})}}catch(x){{}}
if(e.type==="checkbox"||e.type==="radio")e.checked=Boolean(v);
else if(e.tagName==="SELECT"){{const o=Array.from(e.options).find(o=>o.value==String(v)||o.text.trim()===String(v));if(!o)return {{error:"option not found: "+v}};e.value=o.value}}
else{{const proto=e.tagName==="TEXTAREA"?HTMLTextAreaElement.prototype:HTMLInputElement.prototype;const d=Object.getOwnPropertyDescriptor(proto,"value");if(d&&d.set)d.set.call(e,String(v));else e.value=String(v)}}
e.dispatchEvent(new Event("input",{{bubbles:true}}));e.dispatchEvent(new Event("change",{{bubbles:true}}));const rc=e.getBoundingClientRect();return {{set:true,sensitive:sens,x:rc.left+Math.min(rc.width/2,40),y:rc.top+rc.height/2}};"#,
        v = value,
        sel = json!(SENSITIVE)
    )
}

pub(super) async fn form_input(conn: &Conn<'_>, args: &Value) -> Result<Value> {
    let value = args.get("value").cloned().unwrap_or(Value::Null);
    let body = field_body(&value);
    let result = element_call(conn, args, &body).await?;
    if let (Some(x), Some(y)) = (result["x"].as_f64(), result["y"].as_f64()) {
        overlay(conn, &format!("type({x},{y})")).await;
    }
    if result.get("sensitive").and_then(Value::as_bool) == Some(true)
        && let Some(s) = value.as_str()
    {
        remember_secret(s);
    }
    Ok(json!({"set": true}))
}

/// Batch form fill: many fields in one call, same per-field semantics and secret handling.
pub(super) async fn fill_form(conn: &Conn<'_>, args: &Value) -> Result<Value> {
    let fields = args
        .get("fields")
        .and_then(Value::as_array)
        .context("fields array")?;
    if fields.is_empty() {
        bail!("fields is empty");
    }
    let mut results = Vec::new();
    for field in fields {
        let value = field.get("value").cloned().unwrap_or(Value::Null);
        let target = json!({
            "ref": field.get("ref").cloned().unwrap_or(Value::Null),
            "selector": field.get("selector").cloned().unwrap_or(Value::Null),
        });
        let outcome = match element_call(conn, &target, &field_body(&value)).await {
            Ok(result) => {
                if result.get("sensitive").and_then(Value::as_bool) == Some(true)
                    && let Some(s) = value.as_str()
                {
                    remember_secret(s);
                }
                json!({"set": true})
            }
            Err(error) => json!({"set": false, "error": format!("{error:#}")}),
        };
        let mut row = json!({"ref": field.get("ref").cloned().unwrap_or(Value::Null)});
        if let (Some(object), Some(map)) = (row.as_object_mut(), outcome.as_object()) {
            for (key, val) in map {
                object.insert(key.clone(), val.clone());
            }
        }
        results.push(row);
    }
    let filled = results
        .iter()
        .filter(|row| row.get("set").and_then(Value::as_bool) == Some(true))
        .count();
    Ok(json!({"filled": filled, "of": results.len(), "results": results}))
}

/// Cookie names whose values never leave a tool result unmasked.
fn sensitive_cookie(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    ["session", "token", "auth", "sid", "csrf", "xsrf", "otp", "password", "passwd", "secret", "jwt"]
        .iter()
        .any(|part| name.contains(part))
}

pub(super) async fn cookies(conn: &Conn<'_>, args: &Value) -> Result<Value> {
    match args.get("action").and_then(Value::as_str).unwrap_or("list") {
        "list" => {
            let value = conn.request("Network.getCookies", json!({})).await?;
            let cookies = value
                .pointer("/result/cookies")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let rows: Vec<Value> = cookies
                .iter()
                .map(|cookie| {
                    let name = cookie.get("name").and_then(Value::as_str).unwrap_or("");
                    let masked = sensitive_cookie(name);
                    json!({
                        "name": name,
                        "value": if masked { json!(MASKED) } else { cookie.get("value").cloned().unwrap_or(Value::Null) },
                        "domain": cookie.get("domain").cloned().unwrap_or(Value::Null),
                        "path": cookie.get("path").cloned().unwrap_or(Value::Null),
                        "httpOnly": cookie.get("httpOnly").cloned().unwrap_or(Value::Null),
                        "secure": cookie.get("secure").cloned().unwrap_or(Value::Null),
                        "sameSite": cookie.get("sameSite").cloned().unwrap_or(Value::Null),
                        "masked": masked,
                    })
                })
                .collect();
            Ok(json!({"count": rows.len(), "cookies": rows}))
        }
        "set" => {
            let cookies = args
                .get("cookies")
                .and_then(Value::as_array)
                .context("cookies array")?;
            conn.request("Network.setCookies", json!({"cookies": cookies}))
                .await?;
            Ok(json!({"set": cookies.len()}))
        }
        "clear" => {
            if args.get("all").and_then(Value::as_bool) != Some(true) {
                bail!("clear removes every cookie in the browser; pass {{\"all\": true}} to confirm");
            }
            conn.request("Network.clearCookies", json!({})).await?;
            Ok(json!({"cleared": true}))
        }
        other => bail!("unknown cookies action {other} (list/set/clear)"),
    }
}

pub(super) async fn pdf(conn: &Conn<'_>, _args: &Value) -> Result<Value> {
    let value = conn
        .request("Page.printToPDF", json!({"printBackground": true}))
        .await?;
    let data = value
        .pointer("/result/data")
        .and_then(Value::as_str)
        .context("pdf data")?;
    let bytes = super::base64_decode(data).context("decode pdf")?;
    let dir = super::config::artifacts_dir().join("pdf");
    std::fs::create_dir_all(&dir)?;
    let path = dir.join(format!("{}.pdf", super::now_millis()));
    std::fs::write(&path, &bytes)?;
    Ok(json!({"path": path.display().to_string(), "bytes": bytes.len()}))
}

pub(super) async fn scroll_to(conn: &Conn<'_>, args: &Value) -> Result<Value> {
    let r = element_call(conn, args, r#"e.scrollIntoView({block:"center",behavior:"instant"});const rc=e.getBoundingClientRect();return {scrolled:true,scrollY:Math.round(scrollY),x:rc.left+rc.width/2,y:rc.top+rc.height/2};"#).await?;
    if let (Some(x), Some(y)) = (r["x"].as_f64(), r["y"].as_f64()) {
        overlay(conn, &format!("moveTo({x},{y})")).await;
    }
    Ok(json!({"scrolled": true, "scrollY": r["scrollY"]}))
}

pub(super) async fn key(conn: &Conn<'_>, key_name: &str) -> Result<Value> {
    overlay(conn, "key()").await;
    let (code, vk, text) = key_info(key_name);
    let mut down = json!({"type":"keyDown","key":key_name,"code":code,"windowsVirtualKeyCode":vk,"nativeVirtualKeyCode":vk});
    if let Some(t) = text {
        down["text"] = json!(t);
    }
    conn.request("Input.dispatchKeyEvent", down).await?;
    conn.request(
        "Input.dispatchKeyEvent",
        json!({"type":"keyUp","key":key_name,"code":code,"windowsVirtualKeyCode":vk,"nativeVirtualKeyCode":vk}),
    )
    .await?;
    Ok(json!({"key": key_name}))
}

pub(super) async fn scroll(conn: &Conn<'_>, args: &Value) -> Result<Value> {
    let center = conn
        .eval("({x: innerWidth/2, y: innerHeight/2, before: scrollY})")
        .await
        .unwrap_or_else(|_| json!({"x":400.0,"y":300.0,"before":0}));
    let x = args
        .get("x")
        .and_then(Value::as_f64)
        .or_else(|| center.get("x").and_then(Value::as_f64))
        .unwrap_or(400.0);
    let y = args
        .get("y")
        .and_then(Value::as_f64)
        .or_else(|| center.get("y").and_then(Value::as_f64))
        .unwrap_or(300.0);
    let delta_y = args.get("delta_y").and_then(Value::as_f64).unwrap_or(600.0);
    let delta_x = args.get("delta_x").and_then(Value::as_f64).unwrap_or(0.0);
    overlay(conn, &format!("scroll({x},{y},{delta_y})")).await;
    conn.request(
        "Input.dispatchMouseEvent",
        json!({"type":"mouseWheel","x":x,"y":y,"deltaX":delta_x,"deltaY":delta_y}),
    )
    .await?;
    tokio::time::sleep(Duration::from_millis(250)).await;
    let after = conn
        .eval("Math.round(scrollY)")
        .await
        .unwrap_or(Value::Null);
    Ok(
        json!({"scrolled": true, "delta_y": delta_y, "scroll_y_before": center.get("before"), "scroll_y": after}),
    )
}

pub(super) async fn read_page(conn: &Conn<'_>, args: &Value) -> Result<Value> {
    guard(conn).await;
    let max = args
        .get("max_chars")
        .and_then(Value::as_u64)
        .unwrap_or(8_000)
        .clamp(1_000, 20_000);
    let offset = args.get("offset").and_then(Value::as_u64).unwrap_or(0);
    let visible = args
        .get("visible_only")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let end = offset + max;
    let js = format!(
        r#"(()=>{{let t;if({visible}){{const vw=innerWidth,vh=innerHeight;const w=document.createTreeWalker(document.body,NodeFilter.SHOW_TEXT);const out=[];while(w.nextNode()){{const n=w.currentNode;const s=(n.textContent||"").trim();if(!s)continue;const e=n.parentElement;if(!e)continue;const c=getComputedStyle(e);if(c.display==="none"||c.visibility==="hidden"||c.opacity==="0")continue;const r=e.getBoundingClientRect();if(r.width<1||r.height<1||r.bottom<0||r.top>vh||r.right<0||r.left>vw)continue;out.push(s)}}t=out.join("\n")}}else{{const c=document.body?document.body.cloneNode(true):null;if(c)for(const x of c.querySelectorAll("script,style,noscript,svg,template"))x.remove();t=c?(c.innerText||c.textContent||""):"";t=t.replace(/\n{{3,}}/g,"\n\n").trim()}}
return {{title:document.title,url:location.href,offset:{offset},text:t.slice({offset},{end}),truncated:t.length>{end},total_chars:t.length}}}})()"#
    );
    conn.eval(&js).await
}

// ---------------------------------------------------------------------------------------------
// Screenshots
// ---------------------------------------------------------------------------------------------

const MAX_IMAGE_B64: usize = 10 * 1024 * 1024;

/// Capture the page (viewport, full page, or one element). Returns base64 PNG/JPEG + size.
pub(super) async fn capture(
    conn: &Conn<'_>,
    args: &Value,
) -> Result<(String, &'static str, Value)> {
    guard(conn).await;
    let mut params = json!({"format":"png","fromSurface":true});
    let mut meta = json!({});
    if args.get("ref").is_some() || args.get("selector").is_some() {
        let r = element_call(
            conn,
            args,
            r#"e.scrollIntoView({block:"center",behavior:"instant"});const r=e.getBoundingClientRect();return {x:r.left+scrollX,y:r.top+scrollY,w:r.width,h:r.height};"#,
        )
        .await?;
        let w = r["w"].as_f64().unwrap_or(1.0).max(1.0);
        let h = r["h"].as_f64().unwrap_or(1.0).max(1.0);
        params["clip"] =
            json!({"x":r["x"],"y":r["y"],"width":w,"height":h.min(12_000.0),"scale":1});
        params["captureBeyondViewport"] = json!(true);
        meta = json!({"clip": {"x": r["x"], "y": r["y"], "width": w, "height": h}});
    } else if args.get("full_page").and_then(Value::as_bool) == Some(true) {
        let m = conn.request("Page.getLayoutMetrics", json!({})).await?;
        let size = m
            .pointer("/result/cssContentSize")
            .or_else(|| m.pointer("/result/contentSize"))
            .cloned()
            .unwrap_or(json!({}));
        let w = size["width"].as_f64().unwrap_or(1280.0).max(1.0);
        let full_h = size["height"].as_f64().unwrap_or(900.0).max(1.0);
        let h = full_h.min(12_000.0);
        params["clip"] = json!({"x":0,"y":0,"width":w,"height":h,"scale":1});
        params["captureBeyondViewport"] = json!(true);
        meta = json!({"full_page": true, "page_height": full_h, "truncated": full_h > h});
    }
    let mut format: &'static str = "image/png";
    // The overlay is for people watching; it never appears in a capture (design comparisons included).
    overlay(conn, "capture(true)").await;
    let first = conn.request("Page.captureScreenshot", params.clone()).await;
    let mut shot = match first {
        Ok(v) => v,
        Err(e) => {
            overlay(conn, "capture(false)").await;
            return Err(e);
        }
    };
    let mut data = shot
        .pointer("/result/data")
        .and_then(Value::as_str)
        .context("screenshot data")?
        .to_string();
    if data.len() > MAX_IMAGE_B64 {
        params["format"] = json!("jpeg");
        params["quality"] = json!(80);
        format = "image/jpeg";
        for scale in [1.0, 0.6, 0.4] {
            if let Some(clip) = params.get_mut("clip") {
                clip["scale"] = json!(scale);
            }
            shot = conn
                .request("Page.captureScreenshot", params.clone())
                .await?;
            data = shot
                .pointer("/result/data")
                .and_then(Value::as_str)
                .context("screenshot data")?
                .to_string();
            meta["scale"] = json!(scale);
            if data.len() <= MAX_IMAGE_B64 {
                break;
            }
        }
    }
    overlay(conn, "capture(false)").await;
    Ok((data, format, meta))
}

pub(super) async fn screenshot(conn: &Conn<'_>, _ctx: &Ctx<'_>, args: &Value) -> Result<Value> {
    let (data, mime, meta) = capture(conn, args).await?;
    let bytes = super::base64_decode(&data).context("decode screenshot")?;
    let dir = super::config::artifacts_dir().join("screenshots");
    std::fs::create_dir_all(&dir)?;
    let ext = if mime == "image/jpeg" { "jpg" } else { "png" };
    let path = dir.join(format!("{}.{ext}", super::now_millis()));
    std::fs::write(&path, &bytes)?;
    // Stable path for live viewers (Sculta and friends): always the newest capture.
    let _ = std::fs::write(dir.join(format!("latest.{ext}")), &bytes);
    let mut out = json!({"path": path.display().to_string(), "data": data, "mime_type": mime});
    if let (Some(o), Some(m)) = (out.as_object_mut(), meta.as_object()) {
        for (k, v) in m {
            o.insert(k.clone(), v.clone());
        }
    }
    Ok(out)
}

// ---------------------------------------------------------------------------------------------
// Dev tools: eval, wait_for, viewport, inspect, design audit, perf
// ---------------------------------------------------------------------------------------------

fn cap_text(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let cut: String = s.chars().take(max).collect();
    format!("{cut}…[cut: {} more chars]", s.chars().count() - max)
}

fn first_lines(s: &str, n: usize) -> String {
    s.lines().take(n).collect::<Vec<_>>().join("\n")
}

pub(super) async fn eval_tool(conn: &Conn<'_>, args: &Value) -> Result<Value> {
    guard(conn).await;
    let expression = args
        .get("expression")
        .and_then(Value::as_str)
        .context("expression")?;
    let value = conn
        .request(
            "Runtime.evaluate",
            json!({"expression": expression, "returnByValue": true, "awaitPromise": true, "timeout": 10_000, "replMode": true}),
        )
        .await?;
    if let Some(details) = value.pointer("/result/exceptionDetails") {
        let text = details
            .pointer("/exception/description")
            .and_then(Value::as_str)
            .or_else(|| details.get("text").and_then(Value::as_str))
            .unwrap_or("evaluation failed");
        return Ok(json!({"ok": false, "error": first_lines(text, 8)}));
    }
    let result = value
        .pointer("/result/result")
        .cloned()
        .unwrap_or(Value::Null);
    let shown = match result.get("value") {
        Some(v) => v.clone(),
        None => result
            .get("description")
            .cloned()
            .unwrap_or(json!(result.get("type"))),
    };
    let text = if let Some(s) = shown.as_str() {
        s.to_string()
    } else {
        shown.to_string()
    };
    Ok(json!({"ok": true, "type": result.get("type"), "result": cap_text(&text, 20_000)}))
}

pub(super) async fn wait_for(conn: &Conn<'_>, args: &Value) -> Result<Value> {
    let timeout = args
        .get("timeout")
        .and_then(Value::as_f64)
        .unwrap_or(10.0)
        .clamp(0.5, 30.0);
    let check = if let Some(t) = args.get("text").and_then(Value::as_str) {
        format!("(document.body?.innerText||'').includes({})", json!(t))
    } else if let Some(s) = args.get("selector").and_then(Value::as_str) {
        format!(
            "(()=>{{try{{const e=document.querySelector({});if(!e)return false;const r=e.getBoundingClientRect();return r.width>0&&r.height>0}}catch(x){{return false}}}})()",
            json!(s)
        )
    } else if let Some(u) = args.get("url_includes").and_then(Value::as_str) {
        format!("location.href.includes({})", json!(u))
    } else if args.get("gone_selector").is_some() {
        format!("!document.querySelector({})", json!(args["gone_selector"]))
    } else if args.get("network_idle").and_then(Value::as_bool) == Some(true) {
        "(()=>{const n=performance.getEntriesByType('resource').length;const w=window;const ok=document.readyState==='complete'&&w.__openbrowseRes===n;w.__openbrowseRes=n;return ok})()".to_string()
    } else {
        bail!("wait_for needs text, selector, gone_selector, url_includes or network_idle");
    };
    let start = tokio::time::Instant::now();
    let interval = if args.get("network_idle").is_some() {
        700
    } else {
        250
    };
    loop {
        if conn.eval(&check).await.ok().and_then(|v| v.as_bool()) == Some(true) {
            let url = conn.eval("location.href").await.unwrap_or(Value::Null);
            return Ok(
                json!({"ok": true, "waited_ms": start.elapsed().as_millis() as u64, "url": url}),
            );
        }
        if start.elapsed().as_secs_f64() >= timeout {
            return Ok(json!({"ok": false, "error": format!("not seen within {timeout}s")}));
        }
        tokio::time::sleep(Duration::from_millis(interval)).await;
    }
}

pub(super) async fn viewport(conn: &Conn<'_>, args: &Value) -> Result<Value> {
    let preset = args.get("preset").and_then(Value::as_str).unwrap_or("");
    if preset == "reset" {
        conn.request("Emulation.clearDeviceMetricsOverride", json!({}))
            .await?;
        let _ = conn
            .request(
                "Emulation.setTouchEmulationEnabled",
                json!({"enabled": false}),
            )
            .await;
    } else {
        let (w, h, dpr, mobile) = match preset {
            "mobile" => (390.0, 844.0, 3.0, true),
            "tablet" => (820.0, 1180.0, 2.0, true),
            "desktop" => (1440.0, 900.0, 1.0, false),
            "" => (
                args.get("width")
                    .and_then(Value::as_f64)
                    .context("viewport needs preset or width")?,
                args.get("height").and_then(Value::as_f64).unwrap_or(900.0),
                args.get("dpr").and_then(Value::as_f64).unwrap_or(1.0),
                args.get("mobile").and_then(Value::as_bool).unwrap_or(false),
            ),
            other => bail!("unknown preset {other}; use mobile, tablet, desktop or reset"),
        };
        set_metrics(conn, w, h, dpr, mobile).await?;
    }
    tokio::time::sleep(Duration::from_millis(200)).await;
    let now = conn
        .eval("({width: innerWidth, height: innerHeight, dpr: devicePixelRatio, meta_viewport: !!document.querySelector('meta[name=viewport]')})")
        .await?;
    let mut out = json!({"viewport": now, "preset": if preset.is_empty() { Value::Null } else { json!(preset) }});
    if now["meta_viewport"] == json!(false) && matches!(preset, "mobile" | "tablet") {
        out["note"] = json!(
            "this page has no <meta name=\"viewport\">, so mobile browsers lay it out ~980px wide and scale it down; add one for a real mobile layout"
        );
    }
    Ok(out)
}

async fn set_metrics(conn: &Conn<'_>, w: f64, h: f64, dpr: f64, mobile: bool) -> Result<()> {
    conn.request(
        "Emulation.setDeviceMetricsOverride",
        json!({"width": w as i64, "height": h as i64, "deviceScaleFactor": dpr, "mobile": mobile}),
    )
    .await?;
    let _ = conn
        .request(
            "Emulation.setTouchEmulationEnabled",
            json!({"enabled": mobile, "maxTouchPoints": if mobile {5} else {1}}),
        )
        .await;
    Ok(())
}

const COLOR_JS: &str = r#"const parse=(c)=>{const m=/rgba?\(([^)]+)\)/.exec(c||"");if(!m)return null;const p=m[1].split(/[ ,\/]+/).filter(Boolean).map(Number);return {r:p[0],g:p[1],b:p[2],a:p.length>3?p[3]:1}};
const lum=(c)=>{const f=(v)=>{v/=255;return v<=0.03928?v/12.92:Math.pow((v+0.055)/1.055,2.4)};return 0.2126*f(c.r)+0.7152*f(c.g)+0.0722*f(c.b)};
const effBg=(el)=>{for(let x=el;x;x=x.parentElement){const c=parse(getComputedStyle(x).backgroundColor);if(c&&c.a>0.05)return c}return {r:255,g:255,b:255,a:1}};
const ratio=(a,b)=>{const l1=lum(a),l2=lum(b);return +(((Math.max(l1,l2)+0.05)/(Math.min(l1,l2)+0.05)).toFixed(2))};"#;

pub(super) async fn inspect(conn: &Conn<'_>, args: &Value) -> Result<Value> {
    element_call(
        conn,
        args,
        &format!(
            r#"{COLOR_JS}{DESCRIBE_JS}const s=getComputedStyle(e);const r=e.getBoundingClientRect();
const pick=["font-family","font-size","font-weight","line-height","letter-spacing","text-transform","color","background-color","background-image","border","border-radius","box-shadow","padding","margin","gap","display","position","z-index","opacity","width","height","max-width","overflow","cursor"];
const style={{}};for(const k of pick){{const v=s.getPropertyValue(k);if(v&&v!=="none"&&v!=="normal"&&v!=="auto"&&v!=="0px"&&v!=="rgba(0, 0, 0, 0)")style[k]=v}}
const fg=parse(s.color),bg=effBg(e);
const vars={{}};try{{for(const sh of document.styleSheets){{let rules;try{{rules=sh.cssRules}}catch(x){{continue}}for(const rule of rules){{if(!rule.style||!/^(:root|html)$/.test((rule.selectorText||"").trim()))continue;for(const p of rule.style){{if(p.startsWith("--")){{const v=rule.style.getPropertyValue(p).trim();vars[p]=v}}}}}}}}}}catch(x){{}}
const rootCS=getComputedStyle(document.documentElement);const used={{}};for(const p of Object.keys(vars)){{const v=rootCS.getPropertyValue(p).trim();if(!v)continue;for(const k of ["color","background-color","font-family","font-size","border-radius"]){{const cur=s.getPropertyValue(k);const probe=document.createElement("div");probe.style.setProperty(k==="font-family"?"font-family":k,v);document.body.appendChild(probe);const norm=getComputedStyle(probe).getPropertyValue(k);probe.remove();if(norm&&norm===cur)used[k]=(used[k]?used[k]+", ":"")+p}}}}
return {{element:describe(e),text:(e.innerText||"").trim().slice(0,120),box:{{x:Math.round(r.left),y:Math.round(r.top),width:Math.round(r.width),height:Math.round(r.height)}},style,
contrast:fg?{{ratio:ratio(fg,bg),aa_normal:ratio(fg,bg)>=4.5,aa_large:ratio(fg,bg)>=3,background:"rgb("+bg.r+", "+bg.g+", "+bg.b+")"}}:null,tokens_matching:used}};"#
        ),
    )
    .await
}

const AUDIT_JS: &str = r##"(()=>{const tally={colors:{},backgrounds:{},borders:{},fonts:{},sizes:{},weights:{},line_heights:{},spacing:{},radii:{}};
const ex={};const add=(k,v,el)=>{if(!v)return;const t=tally[k];t[v]=(t[v]||0)+1;const key=k+"|"+v;if(!ex[key])ex[key]=[];if(ex[key].length<2)ex[key].push(el.tagName.toLowerCase()+(el.id?"#"+el.id:"")+(el.className&&typeof el.className==="string"&&el.className.trim()?"."+el.className.trim().split(/\s+/)[0]:""))};
const vw=innerWidth;let n=0;
for(const el of document.body.querySelectorAll("*")){if(n>=4000)break;const r=el.getBoundingClientRect();if(r.width<1||r.height<1)continue;const s=getComputedStyle(el);if(s.display==="none"||s.visibility==="hidden")continue;n++;
const hasText=[...el.childNodes].some(c=>c.nodeType===3&&c.textContent.trim());
if(hasText){add("colors",s.color,el);add("fonts",s.fontFamily.split(",")[0].replace(/["']/g,"").trim(),el);add("sizes",s.fontSize,el);add("weights",s.fontWeight,el);add("line_heights",s.lineHeight,el)}
if(s.backgroundColor&&s.backgroundColor!=="rgba(0, 0, 0, 0)")add("backgrounds",s.backgroundColor,el);
if(parseFloat(s.borderTopWidth)>0&&s.borderTopStyle!=="none")add("borders",s.borderTopColor,el);
if(s.borderRadius&&s.borderRadius!=="0px")add("radii",s.borderTopLeftRadius,el);
for(const p of ["paddingTop","paddingRight","paddingBottom","paddingLeft","marginTop","marginBottom","rowGap","columnGap"]){const v=s[p];if(v&&v!=="0px"&&v!=="normal"&&!v.startsWith("-")&&parseFloat(v)<200)add("spacing",v,el)}}
const vars={};try{for(const sh of document.styleSheets){let rules;try{rules=sh.cssRules}catch(x){continue}for(const rule of rules){if(!rule.style||!/^(:root|html)$/.test((rule.selectorText||"").trim()))continue;for(const p of rule.style){if(p.startsWith("--"))vars[p]=rule.style.getPropertyValue(p).trim()}}}}catch(x){}
const norm={};const probe=document.createElement("div");document.body.appendChild(probe);
for(const [k,v] of Object.entries(vars)){probe.style.color="";probe.style.color=v;const c=probe.style.color?getComputedStyle(probe).color:"";if(c)norm[k]=c}probe.remove();
return {elements_scanned:n,tally,examples:ex,root_vars:vars,root_var_colors:norm,viewport_width:vw,url:location.href}})()"##;

/// Values the design tokens allow, pulled from DESIGN.md / CSS / JSON.
#[derive(Default, Debug)]
pub(super) struct Tokens {
    pub colors: HashSet<String>,
    pub fonts: HashSet<String>,
    pub px: HashSet<String>,
}

fn hex_to_rgb(hex: &str) -> Option<String> {
    let h = hex.trim_start_matches('#');
    let (r, g, b, a) = match h.len() {
        3 | 4 => {
            let d = |i: usize| u8::from_str_radix(&h[i..i + 1].repeat(2), 16).ok();
            (d(0)?, d(1)?, d(2)?, if h.len() == 4 { d(3) } else { None })
        }
        6 | 8 => {
            let d = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).ok();
            (d(0)?, d(2)?, d(4)?, if h.len() == 8 { d(6) } else { None })
        }
        _ => return None,
    };
    Some(match a {
        Some(a) if a < 255 => format!("rgba({r}, {g}, {b}, {})", trim_float(a as f64 / 255.0)),
        _ => format!("rgb({r}, {g}, {b})"),
    })
}

fn trim_float(v: f64) -> String {
    let s = format!("{:.2}", v);
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

pub(super) fn parse_tokens(text: &str) -> Tokens {
    let mut t = Tokens::default();
    let hex = regex::Regex::new(r"#(?:[0-9a-fA-F]{8}|[0-9a-fA-F]{6}|[0-9a-fA-F]{3,4})\b").unwrap();
    for m in hex.find_iter(text) {
        if let Some(c) = hex_to_rgb(m.as_str()) {
            t.colors.insert(c);
        }
    }
    let rgb = regex::Regex::new(
        r"rgba?\(\s*(\d{1,3})[\s,]+(\d{1,3})[\s,]+(\d{1,3})(?:[\s,/]+([\d.]+%?))?\s*\)",
    )
    .unwrap();
    for c in rgb.captures_iter(text) {
        let a = c.get(4).map(|m| m.as_str().to_string());
        let color = match a.as_deref() {
            Some(a) if a != "1" && a != "100%" => {
                let v = if let Some(p) = a.strip_suffix('%') {
                    p.parse::<f64>().unwrap_or(100.0) / 100.0
                } else {
                    a.parse::<f64>().unwrap_or(1.0)
                };
                format!("rgba({}, {}, {}, {})", &c[1], &c[2], &c[3], trim_float(v))
            }
            _ => format!("rgb({}, {}, {})", &c[1], &c[2], &c[3]),
        };
        t.colors.insert(color);
    }
    let font = regex::Regex::new(
        r#"(?i)font(?:-family|Family|_family| family)?["']?\s*[:=]\s*["']?([^;\n"'{}]+)"#,
    )
    .unwrap();
    for c in font.captures_iter(text) {
        for name in c[1].split(',') {
            let n = name
                .trim()
                .trim_matches(|ch| ch == '"' || ch == '\'' || ch == '`')
                .trim();
            if !n.is_empty()
                && n.len() < 60
                && !n.chars().next().is_some_and(|ch| ch.is_ascii_digit())
            {
                t.fonts.insert(n.to_ascii_lowercase());
            }
        }
    }
    let px = regex::Regex::new(r"(\d+(?:\.\d+)?)(px|rem)\b").unwrap();
    for c in px.captures_iter(text) {
        let v: f64 = c[1].parse().unwrap_or(0.0);
        let v = if &c[2] == "rem" { v * 16.0 } else { v };
        t.px.insert(format!("{}px", trim_float(v)));
    }
    t
}

pub(super) async fn design_audit(conn: &Conn<'_>, args: &Value) -> Result<Value> {
    let page = conn.eval(AUDIT_JS).await?;
    let tally = page.get("tally").cloned().unwrap_or(json!({}));
    let top = |k: &str, n: usize| -> Vec<Value> {
        let mut items: Vec<(String, u64)> = tally
            .get(k)
            .and_then(Value::as_object)
            .map(|m| {
                m.iter()
                    .map(|(v, c)| (v.clone(), c.as_u64().unwrap_or(0)))
                    .collect()
            })
            .unwrap_or_default();
        items.sort_by(|a, b| b.1.cmp(&a.1));
        items
            .into_iter()
            .take(n)
            .map(|(v, c)| json!({"value": v, "count": c}))
            .collect()
    };
    let mut out = json!({
        "url": page.get("url"),
        "elements_scanned": page.get("elements_scanned"),
        "colors": top("colors", 20),
        "backgrounds": top("backgrounds", 20),
        "borders": top("borders", 12),
        "fonts": top("fonts", 10),
        "font_sizes": top("sizes", 20),
        "font_weights": top("weights", 10),
        "line_heights": top("line_heights", 12),
        "spacing": top("spacing", 25),
        "radii": top("radii", 12),
        "root_vars": page.get("root_vars"),
    });
    let Some(file) = args.get("tokens_file").and_then(Value::as_str) else {
        return Ok(out);
    };
    let path = resolve_path(file);
    let text = std::fs::read_to_string(&path)
        .with_context(|| format!("read tokens file {}", path.display()))?;
    let mut tokens = parse_tokens(&text);
    // Colours defined as :root vars on the page also count as palette when the tokens file names those vars.
    if let Some(vars) = page.get("root_var_colors").and_then(Value::as_object) {
        for (name, color) in vars {
            if text.contains(name.as_str())
                && let Some(c) = color.as_str()
            {
                tokens.colors.insert(c.to_string());
            }
        }
    }
    let examples = page.get("examples").cloned().unwrap_or(json!({}));
    let off = |kind: &str, allowed: &dyn Fn(&str) -> bool| -> Vec<Value> {
        let mut items: Vec<(String, u64)> = tally
            .get(kind)
            .and_then(Value::as_object)
            .map(|m| {
                m.iter()
                    .filter(|(v, _)| !allowed(v))
                    .map(|(v, c)| (v.clone(), c.as_u64().unwrap_or(0)))
                    .collect()
            })
            .unwrap_or_default();
        items.sort_by(|a, b| b.1.cmp(&a.1));
        items
            .into_iter()
            .take(15)
            .map(|(v, c)| json!({"value": v, "count": c, "examples": examples.get(format!("{kind}|{v}"))}))
            .collect()
    };
    let color_ok =
        |v: &str| tokens.colors.contains(v) || v == "rgb(0, 0, 0)" && tokens.colors.is_empty();
    let font_ok =
        |v: &str| tokens.fonts.is_empty() || tokens.fonts.contains(&v.to_ascii_lowercase());
    let px_ok = |v: &str| {
        tokens.px.len() < 4
            || tokens.px.contains(v)
            || v.parse::<f64>().is_err() && !v.ends_with("px")
    };
    let off_colors: Vec<Value> = ["colors", "backgrounds", "borders"]
        .iter()
        .flat_map(|k| {
            off(k, &color_ok).into_iter().map(move |mut v| {
                v["kind"] = json!(k.trim_end_matches('s'));
                v
            })
        })
        .collect();
    out["tokens"] = json!({
        "file": path.display().to_string(),
        "colors": tokens.colors.len(), "fonts": tokens.fonts.iter().collect::<Vec<_>>(), "px_values": tokens.px.len(),
    });
    out["off_tokens"] = json!({
        "colors": off_colors,
        "fonts": if tokens.fonts.is_empty() { json!("no fonts in tokens file") } else { json!(off("fonts", &font_ok)) },
        "font_sizes": if tokens.px.len() < 4 { json!("not enough px/rem values in tokens file") } else { json!(off("sizes", &px_ok)) },
        "spacing": if tokens.px.len() < 4 { json!("not enough px/rem values in tokens file") } else { json!(off("spacing", &px_ok)) },
    });
    Ok(out)
}

pub(super) async fn perf(conn: &Conn<'_>) -> Result<Value> {
    let _ = conn.request("Performance.enable", json!({})).await;
    let metrics = conn.request("Performance.getMetrics", json!({})).await.ok();
    let mut m = serde_json::Map::new();
    if let Some(list) = metrics
        .as_ref()
        .and_then(|v| v.pointer("/result/metrics"))
        .and_then(Value::as_array)
    {
        for item in list {
            let name = item["name"].as_str().unwrap_or("");
            if [
                "JSHeapUsedSize",
                "JSHeapTotalSize",
                "Nodes",
                "Documents",
                "LayoutCount",
                "RecalcStyleCount",
                "ScriptDuration",
                "TaskDuration",
                "JSEventListeners",
            ]
            .contains(&name)
            {
                m.insert(name.to_string(), item["value"].clone());
            }
        }
    }
    let page = conn
        .eval(r#"(async()=>{const n=performance.getEntriesByType("navigation")[0]||{};const r=(v)=>v?Math.round(v):null;
const paint={};for(const p of performance.getEntriesByType("paint"))paint[p.name]=r(p.startTime);
const obs=(type)=>new Promise(res=>{let last=null,sum=0;try{const o=new PerformanceObserver(l=>{for(const e of l.getEntries()){last=e;if(type==="layout-shift"&&!e.hadRecentInput)sum+=e.value}});o.observe({type,buffered:true});setTimeout(()=>{o.disconnect();res(type==="layout-shift"?+sum.toFixed(4):(last?r(last.startTime):null))},250)}catch(e){res(null)}});
const res=performance.getEntriesByType("resource");let bytes=0;const slow=[];for(const e of res){bytes+=e.transferSize||0;if(e.duration>800)slow.push({url:e.name.slice(0,160),ms:r(e.duration)})}
return {url:location.href,ttfb_ms:r(n.responseStart),dom_content_loaded_ms:r(n.domContentLoadedEventEnd),load_ms:r(n.loadEventEnd),first_contentful_paint_ms:paint["first-contentful-paint"]??null,largest_contentful_paint_ms:await obs("largest-contentful-paint"),cumulative_layout_shift:await obs("layout-shift"),resources:res.length,transfer_kb:Math.round(bytes/1024),slow_resources:slow.slice(0,10),dom_nodes:document.getElementsByTagName("*").length}})()"#)
        .await?;
    Ok(json!({"page": page, "metrics": m}))
}

// ---------------------------------------------------------------------------------------------
// Console and network (both backends keep a bounded event buffer)
// ---------------------------------------------------------------------------------------------

fn remote_object_text(v: &Value) -> String {
    v.get("value")
        .map(|x| {
            x.as_str()
                .map(str::to_string)
                .unwrap_or_else(|| x.to_string())
        })
        .or_else(|| {
            v.get("description")
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .or_else(|| {
            v.get("unserializableValue")
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .unwrap_or_else(|| {
            v.get("type")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string()
        })
}

pub(super) async fn console_messages(conn: &Conn<'_>, args: &Value) -> Result<Value> {
    let clear = args.get("clear").and_then(Value::as_bool).unwrap_or(false);
    let level = args.get("level").and_then(Value::as_str).unwrap_or("all");
    let limit = args
        .get("limit")
        .and_then(Value::as_u64)
        .unwrap_or(100)
        .clamp(1, 300) as usize;
    let events = conn.events(clear).await?;
    let mut out: Vec<Value> = Vec::new();
    for e in &events {
        let p = &e["params"];
        let item = match e["method"].as_str() {
            Some("Runtime.consoleAPICalled") => {
                let text = p["args"]
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .map(remote_object_text)
                            .collect::<Vec<_>>()
                            .join(" ")
                    })
                    .unwrap_or_default();
                let frame = &p["stackTrace"]["callFrames"][0];
                json!({"level": match p["type"].as_str() { Some("warning") => "warn", Some(t) => t, None => "log" }, "text": cap_text(&text, 2_000),
                    "source": frame.get("url").map(|u| format!("{}:{}", u.as_str().unwrap_or(""), frame["lineNumber"].as_i64().unwrap_or(0) + 1))})
            }
            Some("Runtime.exceptionThrown") => {
                let d = &p["exceptionDetails"];
                let text = d
                    .pointer("/exception/description")
                    .and_then(Value::as_str)
                    .or_else(|| d["text"].as_str())
                    .unwrap_or("exception");
                let stack: Vec<String> = d
                    .pointer("/stackTrace/callFrames")
                    .and_then(Value::as_array)
                    .map(|fs| {
                        fs.iter()
                            .take(5)
                            .map(|f| {
                                format!(
                                    "{} {}:{}:{}",
                                    f["functionName"]
                                        .as_str()
                                        .filter(|s| !s.is_empty())
                                        .unwrap_or("(anonymous)"),
                                    f["url"].as_str().unwrap_or(""),
                                    f["lineNumber"].as_i64().unwrap_or(0) + 1,
                                    f["columnNumber"].as_i64().unwrap_or(0) + 1
                                )
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                json!({"level": "exception", "text": cap_text(&first_lines(text, 4), 2_000),
                    "source": format!("{}:{}:{}", d["url"].as_str().unwrap_or(""), d["lineNumber"].as_i64().unwrap_or(0) + 1, d["columnNumber"].as_i64().unwrap_or(0) + 1), "stack": stack})
            }
            Some("Log.entryAdded") => {
                let en = &p["entry"];
                json!({"level": en["level"].as_str().map(|l| if l == "warning" { "warn" } else { l }).unwrap_or("log"), "text": cap_text(en["text"].as_str().unwrap_or(""), 2_000),
                    "source": en.get("url").map(|u| format!("{}:{}", u.as_str().unwrap_or(""), en["lineNumber"].as_i64().unwrap_or(0) + 1)), "origin": en["source"]})
            }
            _ => continue,
        };
        let lv = item["level"].as_str().unwrap_or("log");
        let keep = match level {
            "error" => lv == "error" || lv == "exception",
            "warn" => lv == "error" || lv == "exception" || lv == "warn",
            _ => true,
        };
        if keep {
            out.push(item);
        }
    }
    let total = out.len();
    let skip = total.saturating_sub(limit);
    let errors = out
        .iter()
        .filter(|m| matches!(m["level"].as_str(), Some("error") | Some("exception")))
        .count();
    Ok(
        json!({"messages": out.into_iter().skip(skip).collect::<Vec<_>>(), "shown": total.min(limit), "total": total, "errors": errors}),
    )
}

pub(super) async fn network_requests(conn: &Conn<'_>, args: &Value) -> Result<Value> {
    let clear = args.get("clear").and_then(Value::as_bool).unwrap_or(false);
    let only_errors = args
        .get("only_errors")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let filter = args
        .get("url_includes")
        .and_then(Value::as_str)
        .unwrap_or("");
    let limit = args
        .get("limit")
        .and_then(Value::as_u64)
        .unwrap_or(80)
        .clamp(1, 300) as usize;
    let events = conn.events(clear).await?;
    let mut order: Vec<String> = Vec::new();
    let mut reqs: HashMap<String, Value> = HashMap::new();
    for e in &events {
        let p = &e["params"];
        let Some(id) = p["requestId"].as_str() else {
            continue;
        };
        match e["method"].as_str() {
            Some("Network.requestWillBeSent") => {
                if !reqs.contains_key(id) {
                    order.push(id.to_string());
                }
                reqs.insert(id.to_string(), json!({"request_id": id, "method": p["request"]["method"], "url": cap_text(p["request"]["url"].as_str().unwrap_or(""), 300), "type": p["type"], "t0": p["timestamp"]}));
            }
            Some("Network.responseReceived") => {
                if let Some(r) = reqs.get_mut(id) {
                    let resp = &p["response"];
                    r["status"] = resp["status"].clone();
                    r["mime"] = resp["mimeType"].clone();
                    if let (Some(t0), Some(t1)) = (r["t0"].as_f64(), p["timestamp"].as_f64()) {
                        r["ms"] = json!(((t1 - t0) * 1000.0).round());
                    }
                }
            }
            Some("Network.loadingFinished") => {
                if let Some(r) = reqs.get_mut(id) {
                    r["bytes"] = p["encodedDataLength"].clone();
                }
            }
            Some("Network.loadingFailed") => {
                if let Some(r) = reqs.get_mut(id) {
                    r["failed"] = json!(p["errorText"].as_str().unwrap_or("failed"));
                    if p["canceled"].as_bool() == Some(true) {
                        r["canceled"] = json!(true);
                    }
                }
            }
            _ => {}
        }
    }
    let mut out: Vec<Value> = order
        .into_iter()
        .filter_map(|id| reqs.remove(&id))
        .filter(|r| filter.is_empty() || r["url"].as_str().unwrap_or("").contains(filter))
        .filter(|r| {
            !only_errors
                || r["status"].as_u64().unwrap_or(0) >= 400
                || (r.get("failed").is_some() && r.get("canceled").is_none())
        })
        .map(|mut r| {
            if let Some(o) = r.as_object_mut() {
                o.remove("t0");
            }
            r
        })
        .collect();
    let total = out.len();
    let failed = out
        .iter()
        .filter(|r| r["status"].as_u64().unwrap_or(0) >= 400 || r.get("failed").is_some())
        .count();
    out = out.into_iter().skip(total.saturating_sub(limit)).collect();
    Ok(
        json!({"requests": out, "shown": total.min(limit), "total": total, "errors": failed,
        "note": "Events are captured from when the browser tools first attached to this tab; reload to see a full page load."}),
    )
}

pub(super) async fn response_body(conn: &Conn<'_>, args: &Value) -> Result<Value> {
    let id = args
        .get("request_id")
        .and_then(Value::as_str)
        .context("request_id (from network_requests)")?;
    let v = conn
        .request("Network.getResponseBody", json!({"requestId": id}))
        .await
        .context("the body is no longer available (navigate or reload clears it)")?;
    let body = v
        .pointer("/result/body")
        .and_then(Value::as_str)
        .unwrap_or("");
    if v.pointer("/result/base64Encoded").and_then(Value::as_bool) == Some(true) {
        return Ok(json!({"request_id": id, "binary": true, "base64_chars": body.len()}));
    }
    Ok(json!({"request_id": id, "body": cap_text(body, 20_000)}))
}

// ---------------------------------------------------------------------------------------------
// Design comparison
// ---------------------------------------------------------------------------------------------

fn resolve_path(p: &str) -> PathBuf {
    let path = if let Some(rest) = p.strip_prefix("~/") {
        std::env::var_os("HOME")
            .map(|h| PathBuf::from(h).join(rest))
            .unwrap_or_else(|| PathBuf::from(p))
    } else {
        PathBuf::from(p)
    };
    if path.is_absolute() {
        path
    } else {
        std::env::current_dir()
            .map(|d| d.join(&path))
            .unwrap_or(path)
    }
}

pub(super) struct Diff {
    pub mismatch_pct: f64,
    pub regions: Vec<Value>,
    pub diff: image::RgbaImage,
    pub width: u32,
    pub height: u32,
}

/// Pixel diff over the common area. A pixel differs when the summed RGB distance exceeds `threshold`.
/// Changed pixels are clustered on a 16 px grid into regions (largest first).
pub(super) fn diff_images(
    reference: &image::RgbaImage,
    current: &image::RgbaImage,
    threshold: u32,
) -> Diff {
    let w = reference.width().min(current.width());
    let h = reference.height().min(current.height());
    let cell = 16u32;
    let (cw, ch) = (w.div_ceil(cell), h.div_ceil(cell));
    let mut cells = vec![0u32; (cw * ch) as usize];
    let mut diff = image::RgbaImage::new(w, h);
    let mut changed = 0u64;
    for y in 0..h {
        for x in 0..w {
            let a = reference.get_pixel(x, y).0;
            let b = current.get_pixel(x, y).0;
            let d = (a[0] as i32 - b[0] as i32).unsigned_abs()
                + (a[1] as i32 - b[1] as i32).unsigned_abs()
                + (a[2] as i32 - b[2] as i32).unsigned_abs();
            if d > threshold {
                changed += 1;
                cells[((y / cell) * cw + x / cell) as usize] += 1;
                diff.put_pixel(x, y, image::Rgba([230, 30, 30, 255]));
            } else {
                let g = ((a[0] as u32 * 3 + a[1] as u32 * 6 + a[2] as u32) / 10) as u8;
                let g = 200 + g / 5;
                diff.put_pixel(x, y, image::Rgba([g, g, g, 255]));
            }
        }
    }
    // Connected changed cells (≥ 3 % of the cell) become regions.
    let hot: Vec<bool> = cells.iter().map(|&c| c * 100 >= cell * cell * 3).collect();
    let mut seen = vec![false; hot.len()];
    let mut regions: Vec<(u64, u32, u32, u32, u32)> = Vec::new();
    for start in 0..hot.len() {
        if !hot[start] || seen[start] {
            continue;
        }
        let (mut x0, mut y0, mut x1, mut y1, mut px) = (u32::MAX, u32::MAX, 0, 0, 0u64);
        let mut stack = vec![start];
        seen[start] = true;
        while let Some(i) = stack.pop() {
            let (cx, cy) = (i as u32 % cw, i as u32 / cw);
            x0 = x0.min(cx);
            y0 = y0.min(cy);
            x1 = x1.max(cx);
            y1 = y1.max(cy);
            px += cells[i] as u64;
            for (dx, dy) in [
                (-1i32, 0i32),
                (1, 0),
                (0, -1),
                (0, 1),
                (-1, -1),
                (1, 1),
                (-1, 1),
                (1, -1),
            ] {
                let (nx, ny) = (cx as i32 + dx, cy as i32 + dy);
                if nx < 0 || ny < 0 || nx >= cw as i32 || ny >= ch as i32 {
                    continue;
                }
                let j = (ny as u32 * cw + nx as u32) as usize;
                if hot[j] && !seen[j] {
                    seen[j] = true;
                    stack.push(j);
                }
            }
        }
        regions.push((
            px,
            x0 * cell,
            y0 * cell,
            ((x1 + 1) * cell).min(w) - x0 * cell,
            ((y1 + 1) * cell).min(h) - y0 * cell,
        ));
    }
    regions.sort_by(|a, b| b.0.cmp(&a.0));
    let regions = regions
        .into_iter()
        .take(10)
        .map(|(px, x, y, rw, rh)| json!({"x": x, "y": y, "width": rw, "height": rh, "changed_pixels": px}))
        .collect();
    let total = (w as u64 * h as u64).max(1);
    Diff {
        mismatch_pct: (changed as f64 * 10_000.0 / total as f64).round() / 100.0,
        regions,
        diff,
        width: w,
        height: h,
    }
}

fn decode_b64_image(data: &str) -> Result<image::RgbaImage> {
    let bytes = super::base64_decode(data)?;
    Ok(image::load_from_memory(&bytes)
        .context("decode screenshot")?
        .to_rgba8())
}

fn fit_width(img: image::RgbaImage, width: u32) -> image::RgbaImage {
    if img.width() == width || img.width() == 0 {
        return img;
    }
    let h = (img.height() as u64 * width as u64 / img.width() as u64).max(1) as u32;
    image::imageops::resize(&img, width, h, image::imageops::FilterType::Triangle)
}

fn encode_png(img: &image::RgbaImage) -> Result<Vec<u8>> {
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png)?;
    Ok(out.into_inner())
}

fn base64_encode(bytes: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = (b[0] as u32) << 16 | (b[1] as u32) << 8 | b[2] as u32;
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 {
            T[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            T[n as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

/// Compare the current page (or `url`) with a design image file or another URL, at the same viewport.
pub(super) async fn compare(conn: &Conn<'_>, _ctx: &Ctx<'_>, args: &Value) -> Result<Value> {
    let design = args
        .get("design")
        .and_then(Value::as_str)
        .context("design: an image path (png/jpg) or an http(s) URL")?;
    let threshold = args
        .get("threshold")
        .and_then(Value::as_u64)
        .unwrap_or(24)
        .clamp(0, 765) as u32;
    let full_page = args
        .get("full_page")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let design_is_url = design.starts_with("http://") || design.starts_with("https://");
    let original_url = conn
        .eval("location.href")
        .await?
        .as_str()
        .unwrap_or("")
        .to_string();
    let dpr = args
        .get("dpr")
        .and_then(Value::as_f64)
        .unwrap_or(1.0)
        .clamp(1.0, 4.0);

    // 1. The reference image (file now; a URL is captured after the current page).
    let file_ref = if design_is_url {
        None
    } else {
        let path = resolve_path(design);
        let img = image::open(&path)
            .with_context(|| format!("open design image {}", path.display()))?
            .to_rgba8();
        Some(img)
    };

    // 2. Viewport: a design file sets the width (its pixels / dpr); a preset or the current viewport otherwise.
    let mut overridden = false;
    if let Some(preset) = args.get("viewport").and_then(Value::as_str) {
        viewport(conn, &json!({"preset": preset})).await?;
        overridden = preset != "reset";
    } else if let Some(img) = &file_ref {
        let w = (img.width() as f64 / dpr).round();
        let h = conn.eval("innerHeight").await?.as_f64().unwrap_or(900.0);
        set_metrics(conn, w, h, dpr, false).await?;
        overridden = true;
    }

    // 3. The current page (optionally another URL first).
    if let Some(url) = args.get("url").and_then(Value::as_str) {
        conn.request("Page.navigate", json!({"url": url})).await?;
        conn.wait_ready().await;
    }
    tokio::time::sleep(Duration::from_millis(300)).await;
    let current_url = conn
        .eval("location.href")
        .await?
        .as_str()
        .unwrap_or("")
        .to_string();
    let (cur_b64, _, _) = capture(conn, &json!({"full_page": full_page})).await?;
    let current = decode_b64_image(&cur_b64)?;

    // 4. A reference URL: same viewport, then go back to where the page was.
    let reference = match file_ref {
        Some(img) => img,
        None => {
            conn.request("Page.navigate", json!({"url": design}))
                .await?;
            conn.wait_ready().await;
            tokio::time::sleep(Duration::from_millis(300)).await;
            let (b64, _, _) = capture(conn, &json!({"full_page": full_page})).await?;
            let img = decode_b64_image(&b64)?;
            let back = if args.get("url").is_some() {
                current_url.clone()
            } else {
                original_url.clone()
            };
            if !back.is_empty() {
                let _ = conn.request("Page.navigate", json!({"url": back})).await;
                conn.wait_ready().await;
            }
            img
        }
    };
    if overridden && args.get("keep_viewport").and_then(Value::as_bool) != Some(true) {
        let _ = conn
            .request("Emulation.clearDeviceMetricsOverride", json!({}))
            .await;
    }

    // 5. Same width (scale the current capture to the reference), then diff the common height.
    let sizes = json!({"reference": [reference.width(), reference.height()], "current": [current.width(), current.height()]});
    let current = fit_width(current, reference.width());
    let d = diff_images(&reference, &current, threshold);

    let dir = super::config::artifacts_dir()
        .join("compare")
        .join(super::now_millis().to_string());
    std::fs::create_dir_all(&dir)?;
    let save = |name: &str, img: &image::RgbaImage| -> Result<String> {
        let p = dir.join(name);
        std::fs::write(&p, encode_png(img)?)?;
        Ok(p.display().to_string())
    };
    let ref_path = save("reference.png", &reference)?;
    let cur_path = save("current.png", &current)?;
    let diff_path = save("diff.png", &d.diff)?;

    // Side-by-side (reference | current | diff), cropped to the common height and kept small for the model.
    let gap = 12u32;
    let mut sheet = image::RgbaImage::from_pixel(
        d.width * 3 + gap * 2,
        d.height,
        image::Rgba([255, 255, 255, 255]),
    );
    let crop =
        |img: &image::RgbaImage| image::imageops::crop_imm(img, 0, 0, d.width, d.height).to_image();
    image::imageops::overlay(&mut sheet, &crop(&reference), 0, 0);
    image::imageops::overlay(&mut sheet, &crop(&current), (d.width + gap) as i64, 0);
    image::imageops::overlay(&mut sheet, &d.diff, (d.width * 2 + gap * 2) as i64, 0);
    let max_w = 1800u32;
    let sheet = if sheet.width() > max_w {
        fit_width(sheet, max_w)
    } else {
        sheet
    };
    let sheet = if sheet.height() > 2400 {
        image::imageops::crop_imm(&sheet, 0, 0, sheet.width(), 2400).to_image()
    } else {
        sheet
    };
    let sheet_png = encode_png(&sheet)?;
    let sheet_path = dir.join("side-by-side.png");
    std::fs::write(&sheet_path, &sheet_png)?;

    let verdict = if d.mismatch_pct < 0.5 {
        "matches"
    } else if d.mismatch_pct < 5.0 {
        "small differences"
    } else {
        "differs"
    };
    Ok(json!({
        "verdict": verdict,
        "mismatch_pct": d.mismatch_pct,
        "regions": d.regions,
        "compared_area": [d.width, d.height],
        "sizes": sizes,
        "height_differs": reference.height() != current.height(),
        "threshold": threshold,
        "page": current_url,
        "design": design,
        "files": {"reference": ref_path, "current": cur_path, "diff": diff_path, "side_by_side": sheet_path.display().to_string()},
        "hint": "regions are in reference-image pixels; inspect elements there (page_snapshot + inspect) to name the cause",
        "data": base64_encode(&sheet_png),
        "mime_type": "image/png",
    }))
}

/// Every page tool, by name. `None` when `name` is not a page tool (tabs, navigate, close are backend-specific).
pub(super) async fn call(
    conn: &Conn<'_>,
    ctx: &Ctx<'_>,
    name: &str,
    args: &Value,
) -> Option<Result<Value>> {
    OVERLAY_ON.store(
        overlay_enabled(ctx.config_dir),
        std::sync::atomic::Ordering::Relaxed,
    );
    if name != "close_browser" {
        overlay(conn, &format!("show({})", json!(overlay_label(name, args)))).await;
    }
    Some(match name {
        "read_page" => read_page(conn, args).await,
        "page_snapshot" => page_snapshot(conn).await,
        "click" => click(conn, args).await,
        "type" => type_text(conn, args).await,
        "form_input" => form_input(conn, args).await,
        "fill_form" => fill_form(conn, args).await,
        "cookies" => cookies(conn, args).await,
        "pdf" => pdf(conn, args).await,
        "scroll_to" => scroll_to(conn, args).await,
        "key" => match args.get("key").and_then(Value::as_str) {
            Some(k) => key(conn, k).await,
            None => Err(anyhow::anyhow!("key")),
        },
        "scroll" => scroll(conn, args).await,
        "screenshot" => screenshot(conn, ctx, args).await,
        "console_messages" => console_messages(conn, args).await,
        "network_requests" => network_requests(conn, args).await,
        "response_body" => response_body(conn, args).await,
        "eval" => eval_tool(conn, args).await,
        "wait_for" => wait_for(conn, args).await,
        "viewport" => viewport(conn, args).await,
        "inspect" => {
            guard(conn).await;
            inspect(conn, args).await
        }
        "design_audit" => design_audit(conn, args).await,
        "compare" => compare(conn, ctx, args).await,
        "perf" => perf(conn).await,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn masks_sensitive_cookie_names() {
        assert!(sensitive_cookie("connect.sid"));
        assert!(sensitive_cookie("auth_token"));
        assert!(sensitive_cookie("csrftoken"));
        assert!(!sensitive_cookie("theme"));
        assert!(!sensitive_cookie("locale"));
    }

    #[test]
    fn scrubs_secrets_but_not_images() {
        remember_secret("hunter2-secret");
        remember_secret("abc"); // too short: ignored
        let mut v = json!({"text": "pw is hunter2-secret", "data": "hunter2-secret", "list": ["x hunter2-secret"], "n": "abc"});
        scrub(&mut v);
        assert_eq!(v["text"], format!("pw is {MASKED}"));
        assert_eq!(v["data"], "hunter2-secret");
        assert_eq!(v["list"][0], format!("x {MASKED}"));
        assert_eq!(v["n"], "abc");
    }

    #[test]
    fn element_js_checks_refs() {
        let js = with_element(&json!({"ref": "k3f9e1"}), "return {ok:true};").unwrap();
        assert!(js.contains("another page load"));
        assert!(js.contains("gone from the page"));
        assert!(with_element(&json!({}), "").is_err());
    }

    #[test]
    fn parses_design_tokens() {
        let md = "# Colors\n- primary: `#FF6A00`\n- ink: #111\n- muted: rgba(0, 0, 0, 0.5)\n\n## Type\nfont-family: \"Inter\", system-ui\nfontFamily: 'Space Grotesk'\nsizes: 14px 16px 1.5rem 32px\n";
        let t = parse_tokens(md);
        assert!(t.colors.contains("rgb(255, 106, 0)"));
        assert!(t.colors.contains("rgb(17, 17, 17)"));
        assert!(t.colors.contains("rgba(0, 0, 0, 0.5)"));
        assert!(t.fonts.contains("inter"));
        assert!(t.fonts.contains("space grotesk"));
        assert!(t.px.contains("24px"));
        assert!(t.px.contains("14px"));
    }

    #[test]
    fn diffs_images_and_finds_regions() {
        let a = image::RgbaImage::from_pixel(200, 120, image::Rgba([255, 255, 255, 255]));
        let mut b = a.clone();
        for y in 40..80 {
            for x in 100..160 {
                b.put_pixel(x, y, image::Rgba([0, 0, 0, 255]));
            }
        }
        let same = diff_images(&a, &a, 48);
        assert_eq!(same.mismatch_pct, 0.0);
        assert!(same.regions.is_empty());
        let d = diff_images(&a, &b, 48);
        assert!(
            d.mismatch_pct > 9.0 && d.mismatch_pct < 11.0,
            "{}",
            d.mismatch_pct
        );
        let r = &d.regions[0];
        assert!(r["x"].as_u64().unwrap() <= 100 && r["y"].as_u64().unwrap() <= 40);
        assert!(r["width"].as_u64().unwrap() >= 60 && r["height"].as_u64().unwrap() >= 40);
    }

    #[test]
    fn base64_roundtrip() {
        for s in ["", "a", "ab", "abc", "hello world!"] {
            assert_eq!(
                crate::browser::base64_decode(&base64_encode(s.as_bytes())).unwrap(),
                s.as_bytes()
            );
        }
    }
}
