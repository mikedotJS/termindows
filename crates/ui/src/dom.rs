//! Thin helpers over web-sys so the rest of the crate reads like the UI logic it is.

use wasm_bindgen::closure::Closure;
use wasm_bindgen::{JsCast, JsValue};
use web_sys::{Document, Element, HtmlElement, Window};

pub fn win() -> Window {
    web_sys::window().expect("no window")
}
pub fn doc() -> Document {
    win().document().expect("no document")
}
pub fn root() -> HtmlElement {
    doc().document_element().unwrap().unchecked_into()
}
/// `document.getElementById`, panicking on a missing static element.
pub fn id(id: &str) -> HtmlElement {
    doc().get_element_by_id(id).unwrap_or_else(|| panic!("#{id} missing")).unchecked_into()
}
pub fn q(sel: &str) -> Option<HtmlElement> {
    doc().query_selector(sel).ok().flatten().map(|e| e.unchecked_into())
}
pub fn q_in(el: &Element, sel: &str) -> Option<HtmlElement> {
    el.query_selector(sel).ok().flatten().map(|e| e.unchecked_into())
}
pub fn q_all(el: &Element, sel: &str) -> Vec<HtmlElement> {
    let list = el.query_selector_all(sel).unwrap();
    (0..list.length()).filter_map(|i| list.item(i)).map(|n| n.unchecked_into()).collect()
}
pub fn set_html(el: &Element, html: &str) {
    el.set_inner_html(html);
}
/// Turns `el` into the element `html` describes (one root element) without replacing the node:
/// its attributes and contents change, the node stays, so a running or finished CSS animation on
/// it is not started again.
pub fn patch_element(el: &Element, html: &str) {
    let tpl: web_sys::HtmlTemplateElement = doc().create_element("template").unwrap().unchecked_into();
    tpl.set_inner_html(html);
    let Some(new) = tpl.content().first_element_child() else { return };
    let attrs = el.attributes();
    let old: Vec<String> = (0..attrs.length()).filter_map(|i| attrs.item(i)).map(|a| a.name()).collect();
    for name in old {
        if !new.has_attribute(&name) {
            let _ = el.remove_attribute(&name);
        }
    }
    let na = new.attributes();
    for i in 0..na.length() {
        if let Some(a) = na.item(i) {
            if el.get_attribute(&a.name()).as_deref() != Some(a.value().as_str()) {
                let _ = el.set_attribute(&a.name(), &a.value());
            }
        }
    }
    let inner = new.inner_html();
    if el.inner_html() != inner {
        el.set_inner_html(&inner);
    }
}
pub fn hidden(el: &HtmlElement) -> bool {
    el.hidden()
}
pub fn set_hidden(el: &HtmlElement, h: bool) {
    el.set_hidden(h);
}
pub fn attr(el: &Element, name: &str) -> Option<String> {
    el.get_attribute(name)
}
pub fn data(el: &Element, key: &str) -> Option<String> {
    el.get_attribute(&format!("data-{key}"))
}
pub fn closest(target: &Option<web_sys::EventTarget>, sel: &str) -> Option<HtmlElement> {
    let el: Element = target.as_ref()?.dyn_ref::<Element>()?.clone();
    el.closest(sel).ok().flatten().map(|e| e.unchecked_into())
}
pub fn target_el(target: &Option<web_sys::EventTarget>) -> Option<Element> {
    target.as_ref()?.dyn_ref::<Element>().cloned()
}

pub fn listen<E: JsCast + wasm_bindgen::convert::FromWasmAbi + 'static>(t: &web_sys::EventTarget, ev: &str, f: impl FnMut(E) + 'static) {
    let cb = Closure::<dyn FnMut(E)>::new(f);
    t.add_event_listener_with_callback(ev, cb.as_ref().unchecked_ref()).unwrap();
    cb.forget();
}
pub fn listen_capture<E: JsCast + wasm_bindgen::convert::FromWasmAbi + 'static>(t: &web_sys::EventTarget, ev: &str, f: impl FnMut(E) + 'static) {
    let cb = Closure::<dyn FnMut(E)>::new(f);
    t.add_event_listener_with_callback_and_bool(ev, cb.as_ref().unchecked_ref(), true).unwrap();
    cb.forget();
}

/// Timer handles stay JS numbers (`f64`): web-sys narrows them to `i32`, which breaks
/// `clearTimeout`/`clearInterval` whenever the host hands out larger ids.
pub type Handle = f64;
fn call_win(name: &str, args: &[JsValue]) -> JsValue {
    let w = win();
    let f: js_sys::Function = js_sys::Reflect::get(&w, &name.into()).unwrap().unchecked_into();
    let arr = js_sys::Array::new();
    for a in args {
        arr.push(a);
    }
    f.apply(&w, &arr).unwrap_or(JsValue::UNDEFINED)
}
/// `setTimeout(fn, ms)`; fractional delays are passed through like in JS.
pub fn set_timeout(ms: f64, f: impl FnOnce() + 'static) -> Handle {
    let cb = Closure::once_into_js(f);
    call_win("setTimeout", &[cb, JsValue::from_f64(ms)]).as_f64().unwrap_or(0.0)
}
pub fn set_timeout_f(ms: f64, f: impl FnOnce() + 'static) -> Handle {
    set_timeout(ms, f)
}
pub fn clear_timeout(h: Handle) {
    call_win("clearTimeout", &[JsValue::from_f64(h)]);
}
pub fn set_interval(ms: i32, f: impl FnMut() + 'static) -> Handle {
    let cb = Closure::<dyn FnMut()>::new(f);
    let h = call_win("setInterval", &[cb.as_ref().clone(), JsValue::from_f64(ms as f64)]).as_f64().unwrap_or(0.0);
    cb.forget();
    h
}
pub fn clear_interval(h: Handle) {
    call_win("clearInterval", &[JsValue::from_f64(h)]);
}

pub fn random() -> f64 {
    js_sys::Math::random()
}
pub fn now() -> f64 {
    js_sys::Date::now()
}
pub fn perf_now() -> f64 {
    win().performance().map(|p| p.now()).unwrap_or(0.0)
}

fn opts(pairs: &[(&str, &str)]) -> JsValue {
    let o = js_sys::Object::new();
    for (k, v) in pairs {
        js_sys::Reflect::set(&o, &(*k).into(), &(*v).into()).unwrap();
    }
    o.into()
}
pub fn date_at(ms: f64) -> js_sys::Date {
    js_sys::Date::new(&JsValue::from_f64(ms))
}
/// `d.toLocaleTimeString('en-GB',{hour:'2-digit',minute:'2-digit',second:'2-digit'})`
pub fn hhmmss(d: &js_sys::Date) -> String {
    d.to_locale_time_string_with_options("en-GB", &opts(&[("hour", "2-digit"), ("minute", "2-digit"), ("second", "2-digit")])).into()
}
pub fn hhmm(d: &js_sys::Date) -> String {
    d.to_locale_time_string_with_options("en-GB", &opts(&[("hour", "2-digit"), ("minute", "2-digit")])).into()
}
pub fn date_short(d: &js_sys::Date) -> String {
    d.to_locale_date_string("en-GB", &JsValue::UNDEFINED).into()
}
pub fn date_time(d: &js_sys::Date) -> String {
    d.to_locale_string("en-GB", &JsValue::UNDEFINED).into()
}
pub fn date_full(d: &js_sys::Date) -> String {
    d.to_locale_string("en-GB", &opts(&[("dateStyle", "full"), ("timeStyle", "medium")])).into()
}

pub fn storage_get(k: &str) -> Option<String> {
    win().local_storage().ok().flatten()?.get_item(k).ok().flatten()
}
pub fn storage_set(k: &str, v: &str) {
    if let Some(s) = win().local_storage().ok().flatten() {
        let _ = s.set_item(k, v);
    }
}

pub fn selection_text() -> String {
    win().get_selection().ok().flatten().and_then(|s| s.to_string().as_string()).unwrap_or_default()
}
pub fn clipboard_write(t: &str) {
    // Best effort, like `navigator.clipboard.writeText(t).catch(()=>{})`.
    let cb: web_sys::Clipboard = win().navigator().clipboard();
    let p = cb.write_text(t);
    let noop = Closure::<dyn FnMut(JsValue)>::new(|_| {});
    let _ = p.catch(&noop);
    noop.forget();
}
/// Copies `t` as plain text and, alongside, the current selection as HTML whose colors and weights
/// are the ones on screen (inlined, since the page's CSS variables mean nothing elsewhere).
pub fn clipboard_write_html(t: &str) {
    const JS: &str = r#"
const s = getSelection(); let h = '';
if (s.rangeCount) {
  const r = s.getRangeAt(0); const root = r.commonAncestorContainer.nodeType === 1 ? r.commonAncestorContainer : r.commonAncestorContainer.parentNode;
  const w = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
  const esc = (x) => x.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;');
  while (w.nextNode()) {
    const n = w.currentNode; if (!r.intersectsNode(n)) continue;
    let a = 0, b = n.data.length; if (n === r.startContainer) a = r.startOffset; if (n === r.endContainer) b = r.endOffset;
    const c = getComputedStyle(n.parentElement);
    h += '<span style="color:' + c.color + ';font-weight:' + c.fontWeight + '">' + esc(n.data.slice(a, b)) + '</span>';
  }
}
const bg = getComputedStyle(document.getElementById('term') || document.body).backgroundColor;
const html = '<pre style="font-family:' + getComputedStyle(document.body).getPropertyValue('--mono') + ';background:' + bg + '">' + h + '</pre>';
const item = new ClipboardItem({ 'text/plain': new Blob([t], { type: 'text/plain' }), 'text/html': new Blob([html], { type: 'text/html' }) });
navigator.clipboard.write([item]).catch(() => navigator.clipboard.writeText(t).catch(() => {}));
"#;
    let f = js_sys::Function::new_with_args("t", JS);
    if f.call1(&JsValue::NULL, &JsValue::from_str(t)).is_err() {
        clipboard_write(t);
    }
}
/// Selects the word under (x, y): the characters around it up to one of `delims` (or a space).
pub fn select_word_at(x: f64, y: f64, delims: &str) -> bool {
    const JS: &str = r#"
const r = document.caretRangeFromPoint ? document.caretRangeFromPoint(x, y) : null;
if (!r || r.startContainer.nodeType !== 3) return false;
const n = r.startContainer, t = n.data, stop = (c) => c === undefined || /\s/.test(c) || d.includes(c);
let a = r.startOffset, b = r.startOffset;
if (stop(t[a]) && a > 0 && !stop(t[a - 1])) a--, b--;
if (stop(t[a])) return false;
while (a > 0 && !stop(t[a - 1])) a--;
while (b < t.length && !stop(t[b])) b++;
const s = getSelection(), w = document.createRange();
w.setStart(n, a); w.setEnd(n, b); s.removeAllRanges(); s.addRange(w);
return true;
"#;
    let f = js_sys::Function::new_with_args("x,y,d", JS);
    f.call3(&JsValue::NULL, &JsValue::from_f64(x), &JsValue::from_f64(y), &JsValue::from_str(delims)).map(|v| v.as_bool() == Some(true)).unwrap_or(false)
}
/// `navigator.clipboard.writeText(t).then(done,done)`.
pub fn clipboard_write_then(t: &str, done: impl FnOnce() + 'static) {
    let cb: web_sys::Clipboard = win().navigator().clipboard();
    let p = cb.write_text(t);
    let done = std::rc::Rc::new(std::cell::RefCell::new(Some(done)));
    let d2 = done.clone();
    let ok = Closure::<dyn FnMut(JsValue)>::new(move |_| {
        if let Some(f) = done.borrow_mut().take() {
            f()
        }
    });
    let ko = Closure::<dyn FnMut(JsValue)>::new(move |_| {
        if let Some(f) = d2.borrow_mut().take() {
            f()
        }
    });
    let _ = p.then2(&ok, &ko);
    ok.forget();
    ko.forget();
}

pub fn focus(el: &HtmlElement) {
    let _ = el.focus();
}
pub fn focus_no_scroll(el: &HtmlElement) {
    let o = web_sys::FocusOptions::new();
    o.set_prevent_scroll(true);
    let _ = el.focus_with_options(&o);
}
pub fn active_element() -> Option<Element> {
    doc().active_element()
}
pub fn media_matches(q: &str) -> bool {
    win().match_media(q).ok().flatten().map(|m| m.matches()).unwrap_or(false)
}

/// `e.clientX` / `e.clientY` as the double the browser reports (web-sys rounds them to integers).
pub fn client_xy(e: &web_sys::MouseEvent) -> (f64, f64) {
    let g = |k: &str| js_sys::Reflect::get(e, &k.into()).ok().and_then(|v| v.as_f64()).unwrap_or(0.0);
    (g("clientX"), g("clientY"))
}

/// True inside the desktop app (wry injects `window.ipc`).
pub fn is_app() -> bool {
    js_sys::Reflect::get(&win(), &"ipc".into()).map(|v| v.is_object()).unwrap_or(false)
}
/// Sends a window command to the desktop host: "drag", "min", "max" or "close".
pub fn ipc(msg: &str) {
    if let Ok(ipc) = js_sys::Reflect::get(&win(), &"ipc".into()) {
        if let Ok(f) = js_sys::Reflect::get(&ipc, &"postMessage".into()) {
            let _ = f.unchecked_into::<js_sys::Function>().call1(&ipc, &msg.into());
        }
    }
}
