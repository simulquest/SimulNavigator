//! Dépôt externe (glisser-déposer depuis une page) sur la section des onglets.
//!
//! Winit possède déjà la cible OLE de la fenêtre, mais ne lit que `CF_HDROP`.
//! On la remplace par une cible qui conserve le dépôt de fichiers et accepte
//! aussi les URL/textes déposés sur le panneau des onglets.

use std::{cell::Cell, rc::Weak};

use windows::{
    Win32::{
        Foundation::{HGLOBAL, HWND, POINT, POINTL, RECT},
        Graphics::Gdi::ScreenToClient,
        System::{
            Com::{DVASPECT_CONTENT, FORMATETC, IDataObject, STGMEDIUM, TYMED_HGLOBAL},
            DataExchange::RegisterClipboardFormatW,
            Memory::{GlobalLock, GlobalSize, GlobalUnlock},
            Ole::{
                CF_HDROP, CF_TEXT, CF_UNICODETEXT, DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_NONE,
                IDropTarget, IDropTarget_Impl, RegisterDragDrop, ReleaseStgMedium, RevokeDragDrop,
            },
            SystemServices::MODIFIERKEYS_FLAGS,
        },
        UI::HiDpi::GetDpiForWindow,
        UI::{
            Shell::{DragQueryFileW, HDROP},
            WindowsAndMessaging::{GetClientRect, GetCursorPos},
        },
    },
    core::{Ref, Result as WinResult, implement, w},
};

use crate::{Browser, engine_at_index, search::resolve_target};

/// Script injecté dans les pages : mémorise la cible d'un glisser (image, lien
/// ou texte) et la transmet à l'hôte au `dragend`. L'hôte vérifie alors que le
/// curseur est bien sur la section des onglets.
pub(crate) const PAGE_DRAG_JS: &str = r#"
(function(){
  if(window.__simulDragDrop) return;
  window.__simulDragDrop = true;
  var pending = '';
  function payloadFor(e){
    var dt = e.dataTransfer;
    var t = e.target;
    if(t && t.nodeType === 1){
      var img = t.tagName === 'IMG' ? t : (t.closest ? t.closest('img') : null);
      if(img){ try{ var u = img.currentSrc || img.src || ''; if(u) return u; }catch(err){} }
      var a = t.tagName === 'A' ? t : (t.closest ? t.closest('a[href]') : null);
      if(a && a.href) return a.href;
    }
    if(dt){
      try{
        var uri = dt.getData('text/uri-list');
        if(uri){
          var lines = uri.split(/\r?\n/);
          for(var i=0;i<lines.length;i++){
            var line = lines[i].trim();
            if(line && line.charAt(0) !== '#') return line;
          }
        }
        var text = dt.getData('text/plain');
        if(text && /^(https?:|file:)/i.test(text.trim())) return text.trim();
        var html = dt.getData('text/html');
        if(html){
          var m = html.match(/<img[^>]+src\s*=\s*["']?([^"'\s>]+)/i);
          if(m) return m[1].replace(/&amp;/g, '&');
          var h = html.match(/href\s*=\s*["']?([^"'\s>]+)/i);
          if(h) return h[1].replace(/&amp;/g, '&');
        }
        if(text) return text.trim();
      }catch(err){}
    }
    try{
      var sel = window.getSelection ? window.getSelection().toString() : '';
      if(sel) return sel.trim();
    }catch(err){}
    return '';
  }
  document.addEventListener('dragstart', function(e){
    try{ pending = (payloadFor(e) || '').slice(0, 8000); }catch(err){ pending = ''; }
  }, true);
  document.addEventListener('dragend', function(e){
    var p = pending;
    pending = '';
    if(!p) return;
    try{ if(window.ipc) window.ipc.postMessage('SA1D:' + JSON.stringify({payload: p})); }catch(err){}
  }, true);
})();
"#;

#[implement(IDropTarget)]
struct BrowserDropTarget {
    browser: Weak<Browser>,
    hwnd: HWND,
    // Bit 0 : fichiers, bit 1 : texte/URL. Renseigné au DragEnter pour que
    // DragOver puisse confirmer l'effet sans recevoir à nouveau l'objet.
    accepted: Cell<u8>,
}

impl BrowserDropTarget_Impl {
    fn effect(&self, data: Option<&IDataObject>, pt: &POINTL) -> DROPEFFECT {
        let Some(data) = data else {
            return DROPEFFECT_NONE;
        };
        if has_format(data, CF_HDROP.0) {
            return DROPEFFECT_COPY;
        }
        if self.over_tab_panel(pt) && has_text_payload(data) {
            return DROPEFFECT_COPY;
        }
        DROPEFFECT_NONE
    }

    fn over_tab_panel(&self, pt: &POINTL) -> bool {
        let Some(browser) = self.browser.upgrade() else {
            return false;
        };
        point_over_tab_panel(&browser, self.hwnd, pt.x, pt.y)
    }
}

impl IDropTarget_Impl for BrowserDropTarget_Impl {
    fn DragEnter(
        &self,
        pdataobj: Ref<IDataObject>,
        _grfkeystate: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        pdweffect: *mut DROPEFFECT,
    ) -> WinResult<()> {
        let data = pdataobj.as_ref();
        let mut flags = 0u8;
        if let Some(data) = data {
            if has_format(data, CF_HDROP.0) {
                flags |= 1;
            } else {
                // Ne pas refuser un objet Chromium dont les formats ne
                // répondent pas à QueryGetData : le Drop tentera l'extraction.
                flags |= 2;
            }
        }
        self.accepted.set(flags);
        // SAFETY: pointeur fourni par OLE pour la durée du callback.
        unsafe {
            *pdweffect = self.effect(data, pt);
        }
        Ok(())
    }

    fn DragOver(
        &self,
        _grfkeystate: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        pdweffect: *mut DROPEFFECT,
    ) -> WinResult<()> {
        let flags = self.accepted.get();
        let effect = if flags & 1 != 0 {
            DROPEFFECT_COPY
        } else if flags & 2 != 0 && self.over_tab_panel(pt) {
            DROPEFFECT_COPY
        } else {
            DROPEFFECT_NONE
        };
        // SAFETY: pointeur fourni par OLE pour la durée du callback.
        unsafe {
            *pdweffect = effect;
        }
        Ok(())
    }

    fn DragLeave(&self) -> WinResult<()> {
        Ok(())
    }

    fn Drop(
        &self,
        pdataobj: Ref<IDataObject>,
        _grfkeystate: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        pdweffect: *mut DROPEFFECT,
    ) -> WinResult<()> {
        let Some(data) = pdataobj.as_ref() else {
            // SAFETY: pointeur fourni par OLE.
            unsafe {
                *pdweffect = DROPEFFECT_NONE;
            }
            return Ok(());
        };
        let Some(browser) = self.browser.upgrade() else {
            // SAFETY: pointeur fourni par OLE.
            unsafe {
                *pdweffect = DROPEFFECT_NONE;
            }
            return Ok(());
        };
        // Le dépôt de fichiers sur la fenêtre garde son comportement d'origine.
        if let Some(files) = extract_files(data)
            && !files.is_empty()
        {
            for path in files {
                browser.queue_dropped_file(path);
            }
            // SAFETY: pointeur fourni par OLE.
            unsafe {
                *pdweffect = DROPEFFECT_COPY;
            }
            return Ok(());
        }
        if !self.over_tab_panel(pt) {
            // SAFETY: pointeur fourni par OLE.
            unsafe {
                *pdweffect = DROPEFFECT_NONE;
            }
            return Ok(());
        }
        let Some(text) = extract_text_payload(data) else {
            // SAFETY: pointeur fourni par OLE.
            unsafe {
                *pdweffect = DROPEFFECT_NONE;
            }
            return Ok(());
        };
        let engine = browser
            .ui
            .upgrade()
            .map(|ui| engine_at_index(ui.get_engine_index()))
            .unwrap_or_default();
        let target = match resolve_target(&text, engine) {
            Ok(Some(url)) => url,
            Ok(None) => String::new(),
            Err(error) => {
                browser.report_error(error.into());
                String::new()
            }
        };
        let accepted = !target.is_empty() && browser.claim_sidebar_drop();
        if accepted {
            let weak = self.browser.clone();
            // Différer : on ne réentre pas dans Slint pendant le callback OLE.
            slint::Timer::single_shot(std::time::Duration::ZERO, move || {
                if let Some(browser) = weak.upgrade() {
                    browser.open_foreground_tab(&target, "");
                }
            });
        }
        // SAFETY: pointeur fourni par OLE.
        unsafe {
            *pdweffect = if accepted {
                DROPEFFECT_COPY
            } else {
                DROPEFFECT_NONE
            };
        }
        Ok(())
    }
}

impl Browser {
    /// Remplace la cible de dépôt de Winit par celle qui lit aussi les URL et
    /// les textes, tout en continuant d'ouvrir les fichiers déposés.
    pub(crate) fn install_drop_target(&self, hwnd: HWND) {
        // SAFETY: enregistrement OLE sur le thread UI propriétaire de la fenêtre.
        unsafe {
            let _ = RevokeDragDrop(hwnd);
        }
        let target: IDropTarget = BrowserDropTarget {
            browser: self.weak_self.clone(),
            hwnd,
            accepted: Cell::new(0),
        }
        .into();
        // SAFETY: cible COM valide ; OLE en conserve une référence.
        if let Err(error) = unsafe { RegisterDragDrop(hwnd, &target) } {
            eprintln!("Cible de glisser-déposer indisponible : {error}");
        }
    }
}

fn point_over_tab_panel(browser: &Browser, hwnd: HWND, screen_x: i32, screen_y: i32) -> bool {
    let Some(ui) = browser.ui.upgrade() else {
        return false;
    };
    if ui.get_active_tab() != 0 || ui.get_sidebar_width() <= 0.0 {
        return false;
    }
    // POINTL/POINT ont la même disposition ; on passe en coordonnées clientes
    // pour comparer avec la géométrie Slint du panneau.
    let mut point = POINT {
        x: screen_x,
        y: screen_y,
    };
    // SAFETY: handle de notre fenêtre, appel sur le thread UI.
    unsafe {
        let _ = ScreenToClient(hwnd, &mut point);
    }
    let mut rect = RECT::default();
    if unsafe { GetClientRect(hwnd, &mut rect) }.is_err() {
        return false;
    }
    let dpi = unsafe { GetDpiForWindow(hwnd) };
    let scale = if dpi == 0 { 1.0 } else { dpi as f64 / 96.0 };
    let sidebar = (ui.get_sidebar_width() as f64 * scale).round() as i32;
    let top = (ui.get_toolbar_height() as f64 * scale).round() as i32;
    point.x >= 0 && point.x < sidebar && point.y >= top && point.y < rect.bottom
}

impl Browser {
    fn claim_sidebar_drop(&self) -> bool {
        let now = std::time::Instant::now();
        if let Some(previous) = self.sidebar_drop_stamp.get()
            && now.duration_since(previous) < std::time::Duration::from_millis(800)
        {
            return false;
        }
        self.sidebar_drop_stamp.set(Some(now));
        true
    }

    /// Appelé par le script de page au `dragend` : le curseur est encore à
    /// l'endroit du dépôt, on vérifie donc sa position réelle à l'écran.
    pub(crate) fn handle_page_drop(&self, payload: &str) {
        let payload = payload.trim();
        if payload.is_empty() {
            return;
        }
        let Some(hwnd) = self.window_handle() else {
            return;
        };
        let mut point = POINT::default();
        // SAFETY: lecture de la position curseur sur le thread UI.
        if unsafe { GetCursorPos(&mut point) }.is_err() {
            return;
        }
        if !point_over_tab_panel(self, hwnd, point.x, point.y) || !self.claim_sidebar_drop() {
            return;
        }
        let engine = self
            .ui
            .upgrade()
            .map(|ui| engine_at_index(ui.get_engine_index()))
            .unwrap_or_default();
        match resolve_target(payload, engine) {
            Ok(Some(url)) => {
                let weak = self.weak_self.clone();
                slint::Timer::single_shot(std::time::Duration::ZERO, move || {
                    if let Some(browser) = weak.upgrade() {
                        browser.open_foreground_tab(&url, "");
                    }
                });
            }
            Ok(None) => {}
            Err(error) => self.report_error(error.into()),
        }
    }
}

fn format_etc(cf: u16) -> FORMATETC {
    FORMATETC {
        cfFormat: cf,
        ptd: std::ptr::null_mut(),
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
    }
}

fn has_format(data: &IDataObject, cf: u16) -> bool {
    if cf == 0 {
        return false;
    }
    // SAFETY: appel COM sur l'objet de données fourni par OLE.
    unsafe { data.QueryGetData(&format_etc(cf)).is_ok() }
}

fn registered_format(name: windows::core::PCWSTR) -> u16 {
    // SAFETY: chaîne littérale valide, appel sans effet de bord.
    unsafe { RegisterClipboardFormatW(name) as u16 }
}

fn has_text_payload(data: &IDataObject) -> bool {
    [
        CF_UNICODETEXT.0,
        CF_TEXT.0,
        registered_format(w!("UniformResourceLocatorW")),
        registered_format(w!("UniformResourceLocator")),
        registered_format(w!("text/uri-list")),
        registered_format(w!("HTML Format")),
        registered_format(w!("text/html")),
        registered_format(w!("text/plain")),
    ]
    .into_iter()
    .any(|cf| has_format(data, cf))
}

fn read_hglobal(data: &IDataObject, cf: u16) -> Option<Vec<u8>> {
    if cf == 0 {
        return None;
    }
    // SAFETY: obtention d'un STGMEDIUM HGLOBAL puis libération par OLE.
    unsafe {
        let mut medium = data.GetData(&format_etc(cf)).ok()?;
        if medium.tymed & TYMED_HGLOBAL.0 as u32 == 0 {
            ReleaseStgMedium(&mut medium);
            return None;
        }
        let handle: HGLOBAL = medium.u.hGlobal;
        let size = GlobalSize(handle);
        let pointer = GlobalLock(handle);
        let bytes = if pointer.is_null() || size == 0 {
            None
        } else {
            let slice = std::slice::from_raw_parts(pointer as *const u8, size);
            Some(slice.to_vec())
        };
        if !pointer.is_null() {
            let _ = GlobalUnlock(handle);
        }
        ReleaseStgMedium(&mut medium);
        bytes
    }
}

fn utf16_bytes(bytes: &[u8]) -> String {
    let units: Vec<u16> = bytes
        .chunks_exact(2)
        .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
        .take_while(|unit| *unit != 0)
        .collect();
    String::from_utf16_lossy(&units).trim().to_string()
}

fn c_string(bytes: &[u8]) -> String {
    let end = bytes
        .iter()
        .position(|byte| *byte == 0)
        .unwrap_or(bytes.len());
    String::from_utf8_lossy(&bytes[..end]).trim().to_string()
}

fn html_attribute(html: &str, attributes: &[&str]) -> Option<String> {
    let lower = html.to_ascii_lowercase();
    for attribute in attributes {
        let mut from = 0;
        while let Some(offset) = lower[from..].find(attribute) {
            let start = from + offset + attribute.len();
            from = start;
            let rest = &html[start..];
            let Some(quote) = rest.chars().next() else {
                continue;
            };
            let value = if quote == '"' || quote == '\'' {
                let body = &rest[quote.len_utf8()..];
                body.find(quote).map(|end| &body[..end])
            } else {
                rest.split_whitespace()
                    .next()
                    .map(|value| value.trim_end_matches('>'))
            };
            if let Some(value) = value {
                let decoded = value
                    .replace("&amp;", "&")
                    .replace("&quot;", "\"")
                    .replace("&#39;", "'");
                let decoded = decoded.trim();
                if !decoded.is_empty()
                    && !decoded.starts_with("data:")
                    && !decoded.starts_with("javascript:")
                {
                    return Some(decoded.to_string());
                }
            }
        }
    }
    None
}

fn html_image_src(html: &str) -> Option<String> {
    let lower = html.to_ascii_lowercase();
    let mut from = 0;
    while let Some(offset) = lower[from..].find("<img") {
        let tag_start = from + offset;
        let tag_end = lower[tag_start..]
            .find('>')
            .map(|end| tag_start + end)
            .unwrap_or(html.len());
        if let Some(src) = html_attribute(&html[tag_start..tag_end], &["src="]) {
            return Some(src);
        }
        from = tag_end.max(tag_start + 4);
    }
    None
}

fn extract_text_payload(data: &IDataObject) -> Option<String> {
    let url_w = registered_format(w!("UniformResourceLocatorW"));
    if let Some(bytes) = read_hglobal(data, url_w) {
        let text = utf16_bytes(&bytes);
        if !text.is_empty() {
            return Some(text);
        }
    }
    let url_a = registered_format(w!("UniformResourceLocator"));
    if let Some(bytes) = read_hglobal(data, url_a) {
        let text = c_string(&bytes);
        if !text.is_empty() {
            return Some(text);
        }
    }
    let uri_cf = registered_format(w!("text/uri-list"));
    if let Some(bytes) = read_hglobal(data, uri_cf) {
        let text = String::from_utf8_lossy(&bytes);
        if let Some(line) = text
            .lines()
            .map(str::trim)
            .find(|line| !line.is_empty() && !line.starts_with('#'))
        {
            return Some(line.to_string());
        }
    }
    // Une image glissée depuis une page expose son URL dans le HTML (src) ;
    // on la préfère au texte alternatif ou au texte de sélection.
    let mut html_link = None;
    for name in [w!("HTML Format"), w!("text/html")] {
        let cf = registered_format(name);
        if let Some(bytes) = read_hglobal(data, cf) {
            let html = String::from_utf8_lossy(&bytes);
            if let Some(src) = html_image_src(&html) {
                return Some(src);
            }
            if html_link.is_none() {
                html_link = html_attribute(&html, &["href="]);
            }
        }
    }
    if let Some(bytes) = read_hglobal(data, CF_UNICODETEXT.0) {
        let text = utf16_bytes(&bytes);
        if !text.is_empty() {
            return Some(text);
        }
    }
    if let Some(bytes) = read_hglobal(data, CF_TEXT.0) {
        let text = c_string(&bytes);
        if !text.is_empty() {
            return Some(text);
        }
    }
    let plain_cf = registered_format(w!("text/plain"));
    if let Some(bytes) = read_hglobal(data, plain_cf) {
        let text = String::from_utf8_lossy(&bytes).trim().to_string();
        if !text.is_empty() {
            return Some(text);
        }
    }
    html_link
}

fn extract_files(data: &IDataObject) -> Option<Vec<std::path::PathBuf>> {
    let cf = CF_HDROP.0;
    // SAFETY: lecture d'un CF_HDROP HGLOBAL puis libération du medium.
    unsafe {
        let mut medium: STGMEDIUM = data.GetData(&format_etc(cf)).ok()?;
        if medium.tymed & TYMED_HGLOBAL.0 as u32 == 0 {
            ReleaseStgMedium(&mut medium);
            return None;
        }
        let hdrop = HDROP(medium.u.hGlobal.0);
        let count = DragQueryFileW(hdrop, u32::MAX, None);
        let mut files = Vec::new();
        for index in 0..count {
            let len = DragQueryFileW(hdrop, index, None) as usize;
            if len == 0 {
                continue;
            }
            let mut buffer = vec![0u16; len + 1];
            let written = DragQueryFileW(hdrop, index, Some(&mut buffer)) as usize;
            buffer.truncate(written);
            files.push(std::path::PathBuf::from(String::from_utf16_lossy(&buffer)));
        }
        ReleaseStgMedium(&mut medium);
        Some(files)
    }
}
