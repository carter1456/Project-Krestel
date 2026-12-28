// Project Krestel local dashboard.
// Read-only by default: this page only GETs session data and never sends changes
// to the device. Every piece of wireless metadata is untrusted, so all rendering
// goes through DOM APIs that set text (textContent), never HTML strings.
(function () {
  "use strict";

  var SVG_NS = "http://www.w3.org/2000/svg";
  var STORE_KEY = "krestel.preview.v1";
  var THEME_KEY = "krestel.theme";

  // ---------------------------------------------------------------- DOM helpers
  function h(tag, props, children) {
    var node = document.createElement(tag);
    applyProps(node, props);
    appendChildren(node, children);
    return node;
  }
  function s(tag, props, children) {
    var node = document.createElementNS(SVG_NS, tag);
    applyProps(node, props);
    appendChildren(node, children);
    return node;
  }
  function applyProps(node, props) {
    if (!props) return;
    Object.keys(props).forEach(function (k) {
      var v = props[k];
      if (v === null || v === undefined || v === false) return;
      if (k === "class") node.setAttribute("class", v);
      else if (k === "text") node.textContent = String(v);
      else if (k === "on" && typeof v === "object") {
        Object.keys(v).forEach(function (evt) { node.addEventListener(evt, v[evt]); });
      } else if (k.indexOf("on") === 0) {
        return; // never attach inline handler attributes
      } else if (v === true) node.setAttribute(k, "");
      else node.setAttribute(k, String(v));
    });
  }
  function appendChildren(node, children) {
    if (children === null || children === undefined) return;
    if (!Array.isArray(children)) children = [children];
    children.forEach(function (c) {
      if (c === null || c === undefined || c === false) return;
      if (typeof c === "string" || typeof c === "number") node.appendChild(document.createTextNode(String(c)));
      else node.appendChild(c);
    });
  }
  function clear(node) { while (node.firstChild) node.removeChild(node.firstChild); }
  function $(id) { return document.getElementById(id); }

  // Inline SVG icon set (no external icon fonts).
  var ICON_PATHS = {
    cellular: ["M10 13v5", "M6.5 11.5a5 5 0 0 1 7 0", "M3.5 8.5a9 9 0 0 1 13 0"],
    wifi: ["M10 16h.01", "M6.8 12.8a4.5 4.5 0 0 1 6.4 0", "M4 10a8.5 8.5 0 0 1 12 0", "M1.8 7.4a11.5 11.5 0 0 1 16.4 0"],
    subghz: ["M2 10h2l2-5 3 10 3-10 2 5h4"],
    ble: ["M6 6l8 8-4 3V3l4 3-8 8"]
  };
  function radioIcon(radio) {
    var paths = ICON_PATHS[radio] || ICON_PATHS.subghz;
    var svg = s("svg", { viewBox: "0 0 20 20", "aria-hidden": "true", focusable: "false" });
    if (radio === "cellular") svg.appendChild(s("circle", { cx: 10, cy: 17.5, r: 1.1, fill: "currentColor", stroke: "none" }));
    paths.forEach(function (d) { svg.appendChild(s("path", { d: d })); });
    return h("span", { class: "radio-icon" }, svg);
  }

  // ---------------------------------------------------------------- Labels
  var RADIOS = [
    { key: "cellular", name: "Cell", sensor: "cell-diag0" },
    { key: "wifi", name: "Wi-Fi", sensor: "wifi-mon0" },
    { key: "subghz", name: "Sub-GHz", sensor: "esp32-cc1101" },
    { key: "ble", name: "Bluetooth", sensor: "esp32-ble0" }
  ];
  var RADIO_NAME = { cellular: "Cell", wifi: "Wi-Fi", subghz: "Sub-GHz", ble: "Bluetooth", system: "System" };
  var URGENCY = ["green", "yellow", "orange", "red"];
  var CONFIDENCE = ["low", "medium", "high", "confirmed"];
  var URGENCY_WORD = {
    green: "Normal monitoring",
    yellow: "Unusual activity detected",
    orange: "Significant anomaly requiring attention",
    red: "Immediate investigation recommended"
  };
  var CONFIDENCE_WORD = {
    low: "Unusual, not enough evidence yet",
    medium: "Several suspicious signs",
    high: "Strong technical evidence",
    confirmed: "Independently verified"
  };
  function cap(v) { v = String(v || ""); return v.charAt(0).toUpperCase() + v.slice(1); }
  function urgRank(u) { return Math.max(0, URGENCY.indexOf(u)); }
  function confRank(c) { return Math.max(0, CONFIDENCE.indexOf(c)); }

  // Blunt headline rule (PROJECT_KRESTEL.md, event-schema.md):
  // low/medium = cautious plain phrasing, high = "Likely ...", confirmed = straight statement.
  var HEADLINES = {
    cell_imsi_catcher_correlated: { low: "Odd cell tower behavior", medium: "Unusual cell tower behavior", high: "Likely Stingray detected", confirmed: "Stingray detected" },
    cell_identity_request_imsi: { low: "Odd cell tower ID request", medium: "Odd cell tower ID request", high: "Likely Stingray detected", confirmed: "Stingray detected" },
    cell_identity_request_imei: { low: "Odd request for device ID", medium: "Odd request for device ID", high: "Likely Stingray detected", confirmed: "Stingray detected" },
    cell_null_cipher: { low: "Cell connection dropped encryption", medium: "Cell connection dropped encryption", high: "Likely Stingray detected", confirmed: "Stingray detected" },
    cell_rat_downgrade: { low: "Unexpected drop to older network", medium: "Unexpected drop to older network", high: "Likely forced network downgrade", confirmed: "Forced network downgrade confirmed" },
    cell_abrupt_release: { low: "Sudden cell disconnect", medium: "Sudden cell disconnect", high: "Likely forced disconnect", confirmed: "Forced disconnect confirmed" },
    cell_serving_cell: { low: "Connected to cell tower", medium: "Connected to cell tower", high: "Connected to cell tower", confirmed: "Connected to cell tower" },
    cell_serving_cell_change: { low: "Switched cell tower", medium: "Switched cell tower", high: "Switched cell tower", confirmed: "Switched cell tower" },
    cell_tac_change: { low: "Tracking area changed", medium: "Tracking area changed", high: "Tracking area changed", confirmed: "Tracking area changed" },
    wifi_duplicate_ssid: { low: "Wi-Fi name seen twice", medium: "Possible Wi-Fi copycat", high: "Likely fake Wi-Fi copycat", confirmed: "Fake Wi-Fi attack confirmed" },
    wifi_disconnect_frames: { low: "Some Wi-Fi disconnect frames", medium: "Repeated disconnect frames", high: "Likely Wi-Fi disconnect flood", confirmed: "Wi-Fi disconnect flood confirmed" },
    wifi_unusual_ssid: { low: "Wi-Fi network with an odd name", medium: "Wi-Fi network with an odd name", high: "Likely fake Wi-Fi network", confirmed: "Fake Wi-Fi attack confirmed" },
    wifi_beacon: { low: "Wi-Fi network nearby", medium: "Wi-Fi network nearby", high: "Wi-Fi network nearby", confirmed: "Wi-Fi network nearby" },
    wifi_probe: { low: "Wi-Fi device looking for networks", medium: "Wi-Fi device looking for networks", high: "Wi-Fi device looking for networks", confirmed: "Wi-Fi device looking for networks" },
    wifi_channel_coverage: { low: "Wi-Fi channel checked", medium: "Wi-Fi channel checked", high: "Wi-Fi channel checked", confirmed: "Wi-Fi channel checked" },
    wifi_channel_gap: { low: "Wi-Fi channel switch gap", medium: "Wi-Fi channel switch gap", high: "Wi-Fi channel switch gap", confirmed: "Wi-Fi channel switch gap" },
    subghz_repeated_pattern: { low: "433.92 MHz repeated pattern", medium: "433.92 MHz repeated pattern", high: "Likely deliberate Sub-GHz transmission", confirmed: "Deliberate Sub-GHz transmission confirmed" },
    subghz_burst: { low: "Short Sub-GHz burst", medium: "Short Sub-GHz burst", high: "Strong Sub-GHz burst", confirmed: "Strong Sub-GHz burst" },
    subghz_sustained_carrier: { low: "Sub-GHz signal stayed on", medium: "Sub-GHz signal stayed on", high: "Sub-GHz signal stayed on", confirmed: "Sub-GHz signal stayed on" },
    subghz_coverage: { low: "Sub-GHz frequency checked", medium: "Sub-GHz frequency checked", high: "Sub-GHz frequency checked", confirmed: "Sub-GHz frequency checked" },
    subghz_retune_gap: { low: "Sub-GHz retune gap", medium: "Sub-GHz retune gap", high: "Sub-GHz retune gap", confirmed: "Sub-GHz retune gap" },
    subghz_sweep_start: { low: "Sub-GHz sweep started", medium: "Sub-GHz sweep started", high: "Sub-GHz sweep started", confirmed: "Sub-GHz sweep started" },
    ble_unknown_device: { low: "Unknown Bluetooth device", medium: "Unknown Bluetooth device", high: "Unknown Bluetooth device", confirmed: "Unknown Bluetooth device" },
    ble_persistent_sighting: { low: "Unfamiliar Bluetooth tracker nearby", medium: "Unfamiliar Bluetooth tracker nearby", high: "Likely Bluetooth tracker following", confirmed: "Bluetooth tracker following confirmed" },
    ble_addr_rotation_pattern: { low: "Bluetooth address change noted", medium: "Bluetooth address rotation pattern", high: "Likely Bluetooth tracking pattern", confirmed: "Bluetooth tracking confirmed" },
    ble_ad_rate_spike: { low: "Bluetooth device chatty", medium: "Bluetooth device chatty", high: "Bluetooth device chatty", confirmed: "Bluetooth device chatty" },
    heartbeat: { low: "Sensor heartbeat", medium: "Sensor heartbeat", high: "Sensor heartbeat", confirmed: "Sensor heartbeat" }
  };
  function headline(eventType, confidence, freqMhz) {
    var m = HEADLINES[eventType];
    var c = CONFIDENCE.indexOf(confidence) >= 0 ? confidence : "low";
    var text = m ? m[c] : cap(String(eventType || "observation").replace(/_/g, " "));
    if (eventType === "subghz_repeated_pattern" && typeof freqMhz === "number" && freqMhz !== 433.92 && (c === "low" || c === "medium")) {
      text = freqMhz + " MHz repeated pattern";
    }
    return text;
  }
  function isBlunt(conf) { return conf === "high" || conf === "confirmed"; }

  // ---------------------------------------------------------------- Formatting
  function fmtTime(iso) {
    if (!iso) return "time unknown";
    var d = new Date(iso);
    if (isNaN(d.getTime())) return "time unknown";
    return d.toLocaleTimeString([], { hour: "numeric", minute: "2-digit", second: "2-digit" });
  }
  function fmtDateTime(iso) {
    if (!iso) return "time unknown";
    var d = new Date(iso);
    if (isNaN(d.getTime())) return "time unknown";
    return d.toLocaleString([], { month: "short", day: "numeric", hour: "numeric", minute: "2-digit" });
  }
  function fmtDur(ms) {
    var mins = Math.round(ms / 60000);
    if (mins < 60) return mins + " min";
    return Math.floor(mins / 60) + " h " + (mins % 60) + " min";
  }
  function fmtUptime(ms) {
    var sTot = Math.floor(ms / 1000);
    var hh = Math.floor(sTot / 3600), mm = Math.floor((sTot % 3600) / 60);
    return hh > 0 ? hh + " h " + mm + " min" : mm + " min " + (sTot % 60) + " s";
  }
  function num(v, digits) {
    if (typeof v !== "number" || !isFinite(v)) return String(v);
    return digits === undefined ? String(v) : v.toFixed(digits);
  }

  // ---------------------------------------------------------------- State
  var state = {
    sessions: [],
    sessionIndex: 0,
    source: "demo",
    view: "overview",
    timelineMode: "grouped",
    filters: { radio: "all", urgency: "all", confidence: "all", q: "" },
    annotations: loadAnnotations(),
    drawerKey: null,
    lastFocus: null,
    config: null,
    radioKey: "cellular",
    resetArmed: false
  };

  function loadAnnotations() {
    try {
      var raw = localStorage.getItem(STORE_KEY);
      var obj = raw ? JSON.parse(raw) : null;
      if (obj && typeof obj === "object") {
        return {
          expected: obj.expected && typeof obj.expected === "object" ? obj.expected : {},
          saved: obj.saved && typeof obj.saved === "object" ? obj.saved : {},
          notes: obj.notes && typeof obj.notes === "object" ? obj.notes : {},
          history: Array.isArray(obj.history) ? obj.history : []
        };
      }
    } catch (e) { /* storage unavailable or corrupt: start clean */ }
    return { expected: {}, saved: {}, notes: {}, history: [] };
  }
  function saveAnnotations() {
    try { localStorage.setItem(STORE_KEY, JSON.stringify(state.annotations)); } catch (e) { /* ignore */ }
  }

  function session() { return state.sessions[state.sessionIndex]; }

  // Host-normalized monotonic time (ESP32 sensors run on their own boot clock).
  function hostMs(sess, e) {
    var off = sess.host_clock_offsets_ms && sess.host_clock_offsets_ms[e.sensor_id];
    return e.monotonic_ms + (off || 0);
  }
  function wallFor(sess, e) {
    if (e.wall_time) return e.wall_time;
    var start = new Date(sess.session.started_wall).getTime();
    if (isNaN(start)) return null;
    return new Date(start + hostMs(sess, e)).toISOString();
  }
  function wallAtHost(sess, ms) {
    var start = new Date(sess.session.started_wall).getTime();
    return isNaN(start) ? null : new Date(start + ms).toISOString();
  }
  function radioOf(e) {
    if (e.radio_context && e.radio_context.radio && e.radio_context.radio !== "system") return e.radio_context.radio;
    if (e.sensor_id === "esp32-cc1101") return "subghz";
    if (e.sensor_id === "esp32-ble0") return "ble";
    if (e.sensor_id === "wifi-mon0") return "wifi";
    if (e.sensor_id === "cell-diag0") return "cellular";
    return "system";
  }

  // Items are what the UI lists: grouped incidents, raw observations, bookmarks.
  function incidentItems(sess) {
    return (sess.incidents || []).map(function (inc) {
      var idx = inc.observation_indexes || [];
      var first = idx.length ? sess.events[idx[0]] : null;
      var freq = first && first.radio_context ? first.radio_context.frequency_mhz : undefined;
      var t = idx.length ? Math.min.apply(null, idx.map(function (i) { return hostMs(sess, sess.events[i]); })) : 0;
      return {
        key: sess.session.session_id + "/" + inc.id,
        kind: "incident",
        inc: inc,
        radio: inc.radio,
        urgency: inc.urgency,
        confidence: inc.confidence,
        event_type: inc.event_type,
        title: headline(inc.event_type, inc.confidence, freq),
        host_ms: t,
        wall: wallAtHost(sess, t),
        indexes: idx,
        reasons: inc.reasons || [],
        place: inc.place || ""
      };
    });
  }
  function rawItems(sess) {
    return sess.events.map(function (e, i) {
      if (e.event_kind !== "observation") return null;
      var r = radioOf(e);
      return {
        key: sess.session.session_id + "/obs-" + i,
        kind: "observation",
        event: e,
        index: i,
        radio: r,
        urgency: e.classification.urgency,
        confidence: e.confidence,
        event_type: e.classification.event_type,
        title: headline(e.classification.event_type, e.confidence, e.radio_context && e.radio_context.frequency_mhz),
        host_ms: hostMs(sess, e),
        wall: wallFor(sess, e),
        indexes: [i],
        reasons: e.classification.reasons || [],
        place: ""
      };
    }).filter(Boolean);
  }
  function bookmarkItems(sess) {
    return (sess.bookmarks || []).map(function (b, i) {
      return {
        key: sess.session.session_id + "/bm-" + i,
        kind: "bookmark",
        radio: "system",
        urgency: "green",
        confidence: null,
        title: "Field bookmark",
        label: b.label,
        host_ms: b.host_ms,
        wall: wallAtHost(sess, b.host_ms),
        indexes: [],
        reasons: []
      };
    });
  }
  function manualPinItems(sess) {
    var sid = sess.session.session_id;
    return state.pins.filter(function (p) { return p.session_id === sid; }).map(function (p) {
      return { key: sid + "/pin-" + p.id, kind: "manual_pin", radio: "system", urgency: "green", confidence: null, title: "Manual pin", label: p.label, host_ms: 0, indexes: [], reasons: [] };
    });
  }
  function findItem(key) {
    var sess = session();
    var all = incidentItems(sess).concat(rawItems(sess), bookmarkItems(sess), manualPinItems(sess));
    for (var i = 0; i < all.length; i++) if (all[i].key === key) return all[i];
    return null;
  }

  // Text used for search. Includes raw metadata so hostile SSIDs are searchable as plain text.
  function searchText(sess, item) {
    var parts = [item.title, item.event_type || "", RADIO_NAME[item.radio] || "", item.place || "", item.label || ""].concat(item.reasons || []);
    (item.indexes || []).forEach(function (i) {
      var e = sess.events[i];
      if (e) parts.push(JSON.stringify(e));
    });
    return parts.join(" ").toLowerCase();
  }

  // ---------------------------------------------------------------- Pills
  function urgencyPill(u, small) {
    return h("span", { class: "pill pill-urgency u-" + u + (small ? " pill-sm" : ""), title: URGENCY_WORD[u] || "" }, [
      h("span", { class: "pill-k", text: "Urgency" }), cap(u)
    ]);
  }
  function confidencePill(c, small) {
    if (!c) return null;
    return h("span", { class: "pill pill-confidence c-" + c + (small ? " pill-sm" : ""), title: CONFIDENCE_WORD[c] || "" }, [
      h("span", { class: "pill-k", text: "Confidence" }), cap(c)
    ]);
  }
  function pills(u, c, small) {
    return h("span", { class: "pills" }, [urgencyPill(u, small), confidencePill(c, small)]);
  }

  // ---------------------------------------------------------------- Data loading
  function validPayload(p) {
    return p && typeof p === "object" && Array.isArray(p.sessions) ? p : (p && p.session && Array.isArray(p.events) ? { is_example_data: !!p.is_example_data, sessions: [p] } : null);
  }
  function loadData() {
    var demo = validPayload(window.KRESTEL_DEMO);
    var useDemo = function () {
      state.sessions = demo ? demo.sessions : [];
      state.source = "demo";
    };
    var forceDemo = /[?&]demo=1(&|$)/.test(location.search || "");
    if (forceDemo || location.protocol === "file:" || typeof fetch !== "function") { useDemo(); return Promise.resolve(); }
    var ctrl = typeof AbortController === "function" ? new AbortController() : null;
    var timer = ctrl ? setTimeout(function () { ctrl.abort(); }, 2500) : null;
    return fetch("/api/v1/session", { headers: { Accept: "application/json" }, credentials: "same-origin", signal: ctrl ? ctrl.signal : undefined })
      .then(function (res) {
        if (!res.ok) throw new Error("no live session");
        return res.json();
      })
      .then(function (json) {
        var p = validPayload(json);
        if (!p) throw new Error("unexpected payload");
        state.sessions = p.sessions;
        state.source = p.is_example_data ? "demo" : "live";
      })
      .catch(function () { useDemo(); })
      .then(function () { if (timer) clearTimeout(timer); });
  }

  // ---------------------------------------------------------------- Navigation
  var VIEWS = ["overview", "timeline", "map", "coverage", "system", "config", "radio"];
  function parseHash(hash) {
    hash = String(hash || "").replace(/^#/, "");
    if (hash.indexOf("radio:") === 0) {
      var r = RADIO_SLUG[hash.slice(6)];
      return r ? { view: "radio", radio: r } : { view: "overview" };
    }
    if (hash.indexOf("config:") === 0) {
      var c = RADIO_SLUG[hash.slice(7)];
      return { view: "config", tune: c || null };
    }
    return { view: VIEWS.indexOf(hash) >= 0 && hash !== "radio" ? hash : "overview" };
  }
  function hashFor(view) {
    if (view === "radio") return "radio:" + SLUG_OF[state.radioKey];
    return view;
  }
  function showView(view, opts) {
    if (VIEWS.indexOf(view) < 0) view = "overview";
    if (opts && opts.radio) state.radioKey = opts.radio;
    state.view = view;
    if (view !== "config") state.resetArmed = false;
    try {
      var want = "#" + hashFor(view);
      if (location.hash !== want) history.replaceState(null, "", want);
    } catch (e) { /* file:// or restricted history */ }
    VIEWS.forEach(function (v) { $("view-" + v).hidden = v !== view; });
    var navView = view === "radio" ? "overview" : view;
    Array.prototype.forEach.call(document.querySelectorAll(".nav-btn"), function (b) {
      if (b.getAttribute("data-view") === navView) b.setAttribute("aria-current", "page");
      else b.removeAttribute("aria-current");
    });
    $("toast").hidden = true;
    renderView(view);
    if (!opts || !opts.keepScroll) window.scrollTo(0, 0);
  }
  function renderView(view) {
    if (!session()) {
      clear($("view-" + view));
      $("view-" + view).appendChild(h("p", { class: "card empty", text: "No session data available." }));
      return;
    }
    if (view === "overview") renderOverview();
    else if (view === "timeline") renderTimeline();
    else if (view === "coverage") renderCoverage();
    else if (view === "system") renderSystem();
    else if (view === "config") renderConfig();
    else if (view === "radio") renderRadio();
    else if (view === "map") renderMap();
  }
  function updateSourceBadge() {
    var b = $("source-badge");
    if (!b) return;
    var live = state.source === "live";
    b.textContent = live ? "LIVE DAEMON" : "DEMO DATA";
    b.className = "src-badge " + (live ? "src-live" : "src-demo");
    b.title = live
      ? "Live data from the kresteld daemon on this device (recorded sensor input)"
      : "Fake example data for preview. Nothing here came from a real radio.";
  }

  // Live mode: when served by kresteld over http(s), refresh the recorded session
  // periodically. Never runs from file:// (standalone demo), and never when ?demo=1.
  var liveTimer = null;
  function startLiveRefresh() {
    if (liveTimer || state.source !== "live") return;
    if (location.protocol !== "http:" && location.protocol !== "https:") return;
    liveTimer = setInterval(function () {
      if (document.hidden) return;
      fetch("/api/v1/session", { headers: { Accept: "application/json" }, credentials: "same-origin" })
        .then(function (res) { return res.ok ? res.json() : null; })
        .then(function (json) {
          var p = json && validPayload(json);
          if (!p || p.is_example_data) return;
          var before = JSON.stringify(state.sessions);
          if (JSON.stringify(p.sessions) === before) return;
          state.sessions = p.sessions;
          if (state.sessionIndex >= state.sessions.length) state.sessionIndex = 0;
          if (state.view !== "config") renderAll();
        })
        .catch(function () { /* daemon unreachable for a moment; keep last data */ });
    }, 3000);
  }

  function renderAll() {
    updateSourceBadge();
    var banner = $("example-banner");
    var isExample = state.source === "demo" || (session() && session().is_example_data);
    banner.hidden = !isExample;
    renderView(state.view);
  }

  function goTimeline(radio) {
    state.filters = { radio: radio || "all", urgency: "all", confidence: "all", q: "" };
    state.timelineMode = "grouped";
    if (radio && session() && incidentItems(session()).filter(function (it) { return it.radio === radio; }).length === 0) state.timelineMode = "raw";
    showView("timeline");
  }

  // ---------------------------------------------------------------- Overview
  function renderOverview() {
    var root = $("view-overview");
    clear(root);
    var sess = session();
    var incs = incidentItems(sess).sort(function (a, b) {
      return urgRank(b.urgency) - urgRank(a.urgency) || confRank(b.confidence) - confRank(a.confidence) || a.host_ms - b.host_ms;
    });
    var raws = rawItems(sess);
    var historyWindow = sess.history_window;
    if (historyWindow && historyWindow.truncated) {
      root.appendChild(h("p", {
        class: "small muted",
        text: "Showing the most recent " + (historyWindow.loaded_observations || 0).toLocaleString() +
          " of " + (historyWindow.total_observations || 0).toLocaleString() +
          " observations to keep the dashboard responsive. Older records remain stored; use /api/v1/observations?before=<id>&limit=1000 to page backward."
      }));
    }
    var topU = "green";
    incs.forEach(function (it) { if (urgRank(it.urgency) > urgRank(topU)) topU = it.urgency; });
    var worth = incs.filter(function (it) { return it.urgency === "orange" || it.urgency === "red"; }).length;
    var notes = incs.filter(function (it) { return it.urgency === "yellow"; }).length;

    var title, text;
    if (topU === "red") { title = "Something needs a closer look"; text = "A red alert means look soon. It does not automatically mean a confirmed attack; check the confidence and the reasons."; }
    else if (topU === "orange") { title = "A few things stood out"; text = "Some significant anomalies were recorded. Open each one to see why it was flagged."; }
    else if (topU === "yellow") { title = "Mostly quiet, a few odd notes"; text = "Only unusual activity was recorded. Nothing rose to a significant anomaly."; }
    else { title = "All quiet around you"; text = "Nothing unusual was recorded on any radio during this session."; }
    if (!incs.length && raws.length) { title = "Nothing unusual recorded"; }

    var picker = h("div", { class: "session-pick" }, [
      h("label", { for: "session-select", text: "Session" }),
      h("select", { id: "session-select", on: { change: function (ev) { state.sessionIndex = Number(ev.target.value) || 0; renderAll(); } } },
        state.sessions.map(function (sx, i) {
          var o = h("option", { value: i, text: sx.session.title });
          if (i === state.sessionIndex) o.selected = true;
          return o;
        }))
    ]);

    var hero = h("div", { class: "card hero u-" + topU }, [
      h("div", { class: "hero-top" }, [
        h("div", {}, [
          h("div", { class: "hero-kicker", id: "hero-nick" }, [h("span", { class: "hero-device", text: displayName() }), " · All-around status"]),
          h("h1", { class: "hero-title", id: "overview-title", text: title })
        ]),
        picker
      ]),
      h("p", { class: "hero-text", text: text }),
      h("div", { class: "pills" }, [urgencyPill(topU), h("span", { class: "small muted", text: URGENCY_WORD[topU] })]),
      h("div", { class: "hero-meta" }, [
        h("span", {}, [h("b", { text: sess.session.place || "" })]),
        h("span", {}, ["Started ", h("b", { text: fmtDateTime(sess.session.started_wall) })]),
        h("span", {}, ["Length ", h("b", { text: fmtDur(sess.session.duration_ms) })])
      ]),
      h("div", { class: "stat-row" }, [
        stat(worth, "Worth a closer look"),
        stat(notes, "Unusual notes"),
        stat(raws.length, "Raw observations"),
        stat((sess.bookmarks || []).length, "Field bookmarks")
      ])
    ]);
    root.appendChild(hero);

    // Radio cards
    var radioCards = RADIOS.map(function (r) {
      var sensor = (sess.sensors || []).filter(function (x) { return x.radio === r.key; })[0] || {};
      var mine = incs.filter(function (it) { return it.radio === r.key; });
      var u = "green";
      mine.forEach(function (it) { if (urgRank(it.urgency) > urgRank(u)) u = it.urgency; });
      var obs = rawItems(sess).filter(function (it) { return it.radio === r.key; }).sort(function (a, b) { return b.host_ms - a.host_ms; });
      var lastInteresting = mine.slice().sort(function (a, b) { return b.host_ms - a.host_ms; })[0];
      var activity = lastInteresting ? lastInteresting.title : (obs.length ? obs[0].title : "No observations yet");
      var st = sensor.state || "missing";
      var paused = !moduleOn(r.key);
      return h("button", {
        type: "button", class: "radio-card u-" + u + (paused ? " is-paused" : ""),
        "aria-label": r.name + ": " + activity + ". Open " + r.name + " page",
        on: { click: function () { goRadio(r.key); } }
      }, [
        h("div", { class: "radio-head" }, [
          radioIcon(r.key),
          h("div", {}, [h("div", { class: "radio-name", text: r.name }), h("div", { class: "radio-sensor mono", text: r.sensor })]),
          paused ? h("span", { class: "hb hb-paused" }, [h("span", { class: "hb-dot" }), "Paused in config"])
            : h("span", { class: "hb" + (st !== "ok" ? " hb-" + st : "") }, [h("span", { class: "hb-dot" }), st === "ok" ? "Alive" : cap(st)])
        ]),
        h("div", { class: "radio-activity", text: activity }),
        h("div", { class: "radio-foot" }, [
          h("span", { text: (sensor.observations !== undefined ? sensor.observations : obs.length) + " observations" }),
          h("span", { text: "Heartbeat " + (sensor.last_heartbeat_s_ago !== undefined ? sensor.last_heartbeat_s_ago + " s ago" : "n/a") })
        ]),
        mine.length ? pills(mine[0].urgency, mine[0].confidence, true) : h("span", { class: "pills" }, urgencyPill("green", true))
      ]);
    });
    root.appendChild(h("div", { class: "section-head" }, [h("h2", { class: "section-title", text: "Your four radios" }), h("span", { class: "section-sub", text: "Tap a radio to open its page" })]));
    root.appendChild(h("div", { class: "radio-grid" }, radioCards));

    // Callouts
    root.appendChild(h("div", { class: "section-head" }, [
      h("h2", { class: "section-title", text: "Worth a look" }),
      h("button", { type: "button", class: "btn", text: "Open full timeline", on: { click: function () { goTimeline("all"); } } })
    ]));
    var list = h("div", { class: "incident-list" });
    if (!incs.length) list.appendChild(h("p", { class: "card empty", text: "No grouped incidents in this session. Raw observations are still in the timeline." }));
    incs.forEach(function (it) { list.appendChild(incidentRow(it)); });
    root.appendChild(list);

    root.appendChild(h("p", { class: "small muted", text: "Alert early. Record everything observable. Preserve context. Investigate afterward." }));
  }
  function stat(n, label) {
    return h("div", { class: "stat" }, [h("div", { class: "stat-num", text: String(n) }), h("div", { class: "stat-label", text: label })]);
  }

  // Short label of the thing observed (SSID, BLE name/address, cell id, frequency).
  // Returned as plain text and only ever inserted via text nodes.
  function subjectOf(sess, it) {
    var evs = (it.indexes || []).map(function (i) { return sess.events[i]; }).filter(Boolean);
    for (var k = 0; k < evs.length; k++) {
      var m = evs[k].measurements || {};
      if (typeof m.ssid === "string") return "“" + m.ssid + "”" + (m.bssid ? " · " + m.bssid : "");
      if (m.name || m.address) return (m.name ? "“" + m.name + "” · " : "") + (m.address || "");
      if (it.radio === "cellular" && m.serving_cell_id) return "Cell " + m.serving_cell_id;
      if (it.radio === "subghz" && evs[k].radio_context && evs[k].radio_context.frequency_mhz) return evs[k].radio_context.frequency_mhz + " MHz";
    }
    return "";
  }

  function incidentRow(it) {
    var sess = session();
    var ann = state.annotations;
    var flags = [];
    if (ann.expected[it.key]) flags.push("Marked expected");
    if (ann.saved[it.key]) flags.push("Saved for research");
    if (ann.notes[it.key]) flags.push("Has note");
    var meta = [
      it.kind !== "bookmark" ? h("span", { class: "radio-tag", text: RADIO_NAME[it.radio] || it.radio }) : h("span", { class: "radio-tag", text: "Bookmark" }),
      h("span", { text: fmtTime(it.wall) })
    ];
    if (it.place) meta.push(h("span", { text: it.place }));
    var subj = subjectOf(sess, it);
    if (subj) meta.push(h("span", { class: "subject", text: subj }));
    if (it.kind === "incident") meta.push(h("span", { text: it.indexes.length + (it.indexes.length === 1 ? " observation" : " observations") }));
    if (it.kind === "observation" && it.event) meta.push(h("span", { class: "kind-tag mono", text: it.event_type }));
    flags.forEach(function (f) { meta.push(h("span", { class: "flag", text: f })); });

    var why = it.kind === "bookmark" ? it.label : (it.reasons && it.reasons.length ? it.reasons[0] : "");
    var main = h("div", { class: "incident-main" }, [
      h("div", { class: "incident-title" + (isBlunt(it.confidence) ? " blunt" : ""), text: it.title }),
      h("div", { class: "incident-meta" }, meta),
      why ? h("div", { class: "incident-why", text: why }) : null
    ]);
    var side = h("div", { class: "incident-side" }, [
      it.kind === "bookmark" ? null : pills(it.urgency, it.confidence, true)
    ]);
    return h("button", {
      type: "button",
      class: "incident u-" + it.urgency + (it.kind === "bookmark" ? " bookmark-row" : ""),
      on: { click: function (ev) { openDrawer(it.key, ev.currentTarget); } }
    }, [h("span", { class: "incident-bar" }), main, side]);
  }

  // ---------------------------------------------------------------- Timeline
  function renderTimeline() {
    var root = $("view-timeline");
    clear(root);
    var sess = session();
    root.appendChild(h("div", { class: "section-head" }, [
      h("h1", { class: "section-title", id: "timeline-title", text: "Timeline" }),
      h("span", { class: "section-sub", text: "Grouped incidents keep their raw observations attached" })
    ]));

    var modes = [["grouped", "Grouped incidents"], ["raw", "All raw observations"], ["bookmarks", "Field bookmarks"]];
    var seg = h("div", { class: "segmented", role: "group", "aria-label": "Timeline mode" }, modes.map(function (m) {
      return h("button", { type: "button", text: m[1], "aria-pressed": state.timelineMode === m[0] ? "true" : "false", on: { click: function () { state.timelineMode = m[0]; renderTimeline(); } } });
    }));

    function chip(label, active, cls, onClick, extraClass) {
      return h("button", { type: "button", class: "chip " + (extraClass || "") + " " + (cls || ""), text: label, "aria-pressed": active ? "true" : "false", on: { click: onClick } });
    }
    var f = state.filters;
    var radioRow = h("div", { class: "filter-row" }, [h("span", { class: "filter-label", text: "Radio" })].concat(
      [["all", "All"]].concat(RADIOS.map(function (r) { return [r.key, r.name]; })).map(function (r) {
        return chip(r[1], f.radio === r[0], "", function () { f.radio = r[0]; renderTimeline(); });
      })));
    var urgRow = h("div", { class: "filter-row" }, [h("span", { class: "filter-label", text: "Urgency" })].concat(
      [["all", "Any"]].concat(URGENCY.map(function (u) { return [u, cap(u)]; })).map(function (u) {
        return chip(u[1], f.urgency === u[0], u[0] !== "all" ? "u-" + u[0] : "", function () { f.urgency = u[0]; renderTimeline(); }, u[0] !== "all" ? "u-chip" : "");
      })));
    var confRow = h("div", { class: "filter-row" }, [h("span", { class: "filter-label", text: "Confidence" })].concat(
      [["all", "Any"]].concat(CONFIDENCE.map(function (c) { return [c, cap(c)]; })).map(function (c) {
        return chip(c[1], f.confidence === c[0], "", function () { f.confidence = c[0]; renderTimeline(); }, c[0] !== "all" ? "c-chip" : "");
      })));
    var search = h("input", {
      type: "search", class: "search", id: "timeline-search", placeholder: "Search names, reasons, addresses…", "aria-label": "Search timeline",
      value: f.q,
      on: { input: function (ev) { f.q = ev.target.value; renderTimelineList(); } }
    });
    root.appendChild(h("div", { class: "card toolbar" }, [seg, radioRow, urgRow, confRow, search, h("div", { class: "result-count", id: "result-count" })]));
    root.appendChild(h("div", { class: "incident-list", id: "timeline-list" }));
    renderTimelineList();
  }

  function renderTimelineList() {
    var list = $("timeline-list");
    if (!list) return;
    clear(list);
    var sess = session();
    var f = state.filters;
    var items;
    if (state.timelineMode === "raw") items = rawItems(sess);
    else if (state.timelineMode === "bookmarks") items = bookmarkItems(sess);
    else items = incidentItems(sess);
    var q = f.q.trim().toLowerCase();
    items = items.filter(function (it) {
      if (f.radio !== "all" && it.radio !== f.radio) return false;
      if (f.urgency !== "all" && it.urgency !== f.urgency) return false;
      if (f.confidence !== "all" && it.confidence !== f.confidence) return false;
      if (q && searchText(sess, it).indexOf(q) < 0) return false;
      return true;
    }).sort(function (a, b) { return a.host_ms - b.host_ms; });

    // In grouped/raw views, show field bookmarks inline as context markers.
    if (state.timelineMode !== "bookmarks" && f.urgency === "all" && f.confidence === "all" && f.radio === "all" && !q) {
      items = items.concat(bookmarkItems(sess)).sort(function (a, b) { return a.host_ms - b.host_ms; });
    }
    var count = $("result-count");
    if (count) count.textContent = items.length + (items.length === 1 ? " entry" : " entries") + ", oldest first";
    if (!items.length) { list.appendChild(h("p", { class: "card empty", text: "Nothing matches these filters." })); return; }
    items.forEach(function (it) { list.appendChild(incidentRow(it)); });
  }

  // ---------------------------------------------------------------- Coverage
  function renderCoverage() {
    var root = $("view-coverage");
    clear(root);
    var sess = session();
    var cov = sess.coverage || {};
    root.appendChild(h("div", { class: "section-head" }, [
      h("h1", { class: "section-title", id: "coverage-title", text: "Sensor coverage" }),
      h("span", { class: "section-sub", text: "What was actually listened to, and what was missed" })
    ]));
    if (cov.window_limited) {
      root.appendChild(h("p", { class: "small muted", text: "Coverage calculations use the most recent " + (cov.window_observations || 0).toLocaleString() + " observations, not the entire stored history." }));
    }

    var covCols = h("div", { class: "two-col" });
    root.appendChild(covCols);
    // Wi-Fi
    var w = cov.wifi || { channels: [] };
    var wifiTotal = w.channels.reduce(function (a, c) { return a + c.observed_s; }, 0);
    var unheard = w.channels.filter(function (c) { return !c.observed_s; }).map(function (c) { return c.channel; });
    covCols.appendChild(h("div", { class: "card" }, [
      h("div", { class: "section-head" }, [h("h2", { class: "card-title", text: "Wi-Fi channel coverage" }), h("span", { class: "section-sub mono", text: "wifi-mon0" })]),
      h("p", { class: "note", text: "One Wi-Fi radio listens to one channel at a time and hops between them in turn. These bars are time spent on each channel, not simultaneous coverage." }),
      h("div", { class: "chart-wrap" }, wifiChart(w.channels)),
      h("div", { class: "legend" }, [
        h("span", {}, [h("i", { class: "swatch sw-bar" }), "Time observed on channel"]),
        h("span", {}, [h("i", { class: "swatch sw-gap" }), "Not monitored"])
      ]),
      h("div", { class: "table-wrap" }, h("table", {}, [
        h("thead", {}, h("tr", {}, [h("th", { text: "Channel" }), h("th", { class: "num", text: "Observed" }), h("th", { class: "num", text: "Share of listening" }), h("th", { class: "num col-extra", text: "Visits" }), h("th", { class: "num col-extra", text: "Frames" }), h("th", { class: "col-extra", text: "Priority" })])),
        h("tbody", {}, w.channels.map(function (c) {
          return h("tr", {}, [
            h("td", { text: "Ch " + c.channel }),
            h("td", { class: "num", text: c.observed_s ? fmtSecs(c.observed_s) : "not monitored" }),
            h("td", { class: "num", text: wifiTotal ? (100 * c.observed_s / wifiTotal).toFixed(1) + "%" : "0%" }),
            h("td", { class: "num col-extra", text: String(c.dwells) }),
            h("td", { class: "num col-extra", text: c.frames.toLocaleString() }),
            h("td", { class: "col-extra", text: c.priority })
          ]);
        }))
      ])),
      h("p", { class: "small muted", text: "Profile: " + (w.profile || "n/a") + ". Channel switches: " + (w.switch_gaps || 0).toLocaleString() + " gaps averaging " + (w.switch_gap_ms_avg || 0) + " ms, about " + fmtSecs(w.gap_total_s || 0) + " total not listening." }),
      unheard.length ? h("p", { class: "small muted", text: "Unmonitored: channels " + unheard.join(", ") + ". " + (w.unmonitored_note || "") }) : null
    ]));

    // Sub-GHz
    var sg = cov.subghz || { frequencies: [], gaps: [] };
    covCols.appendChild(h("div", { class: "card" }, [
      h("div", { class: "section-head" }, [h("h2", { class: "card-title", text: "Sub-GHz sequential sweep" }), h("span", { class: "section-sub mono", text: "esp32-cc1101" })]),
      h("p", { class: "note", text: "The CC1101 checks 315 → 433.92 → 868 → 915 MHz one after another. A four-frequency sweep is sequential observation, not simultaneous reception." }),
      sweepStrip(sg),
      h("div", { class: "legend" }, [
        h("span", {}, [h("i", { class: "swatch sw-bar" }), "Share of session spent listening"]),
        h("span", {}, [h("i", { class: "swatch sw-occ" }), "Frequency occupancy (thin orange line)"])
      ]),
      h("p", { class: "small muted", text: (sg.sweep_cycles || 0).toLocaleString() + " sweep cycles. Total gaps (retunes + overruns): about " + fmtSecs(sg.gap_total_s || 0) + "." })
    ]));

    // Sensor health
    root.appendChild(h("div", { class: "card" }, [
      h("h2", { class: "card-title", text: "Sensor health" }),
      h("div", { class: "table-wrap" }, h("table", {}, [
        h("thead", {}, h("tr", {}, [h("th", { text: "Sensor" }), h("th", { text: "State" }), h("th", { text: "Uptime" }), h("th", { text: "Last heartbeat" }), h("th", { class: "num", text: "Dropped" }), h("th", { class: "num", text: "Observations" }), h("th", { text: "Notes" })])),
        h("tbody", {}, (sess.sensors || []).map(function (sn) {
          return h("tr", {}, [
            h("td", {}, [h("div", { text: sn.name }), h("div", { class: "mono small muted", text: sn.sensor_id })]),
            h("td", {}, h("span", { class: "state state-" + sn.state, text: sn.state === "ok" ? "Active" : cap(sn.state) })),
            h("td", { text: fmtUptime(sn.uptime_ms || 0) }),
            h("td", { text: sn.last_heartbeat_s_ago + " s before session end" }),
            h("td", { class: "num", text: String(sn.dropped_count) }),
            h("td", { class: "num", text: String(sn.observations) }),
            h("td", { class: "small muted", text: sn.note || "" })
          ]);
        }))
      ])),
      h("p", { class: "small muted", text: "Dropped counts are events lost from a sensor's serial ring buffer or scan queue. They are recorded so gaps in the record are visible." })
    ]));
  }
  function fmtSecs(sec) {
    if (sec < 60) return Math.round(sec) + " s";
    return Math.floor(sec / 60) + " min " + Math.round(sec % 60) + " s";
  }

  function wifiChart(channels) {
    var W = 640, H = 230, padL = 46, padR = 10, padT = 16, padB = 42;
    var max = Math.max.apply(null, channels.map(function (c) { return c.observed_s; }).concat([60]));
    var step = niceStep(max);
    var top = Math.ceil(max / step) * step;
    var svg = s("svg", { class: "chart", viewBox: "0 0 " + W + " " + H, role: "img", "aria-label": "Wi-Fi time observed per channel" });
    var plotH = H - padT - padB, plotW = W - padL - padR;
    for (var v = 0; v <= top; v += step) {
      var y = padT + plotH - (v / top) * plotH;
      svg.appendChild(s("line", { class: "grid", x1: padL, x2: W - padR, y1: y, y2: y }));
      svg.appendChild(s("text", { class: "axis-label", x: padL - 8, y: y + 4, "text-anchor": "end", text: v === 0 ? "0" : (Math.round(v / 6) / 10) + "m" }));
    }
    var bw = plotW / channels.length;
    channels.forEach(function (c, i) {
      var x = padL + i * bw + bw * 0.18;
      var wdt = bw * 0.64;
      if (c.observed_s > 0) {
        var bh = (c.observed_s / top) * plotH;
        svg.appendChild(s("rect", { class: "bar", x: x, y: padT + plotH - bh, width: wdt, height: bh, rx: 3 }));
        svg.appendChild(s("text", { x: x + wdt / 2, y: padT + plotH - bh - 4, "text-anchor": "middle", text: Math.round(c.observed_s / 60) + "m" }));
      } else {
        svg.appendChild(s("rect", { class: "bar-gap", x: x, y: padT, width: wdt, height: plotH, rx: 3 }));
        svg.appendChild(s("text", { class: "axis-label", x: x + wdt / 2, y: padT + plotH / 2, "text-anchor": "middle", text: "gap" }));
      }
      svg.appendChild(s("text", { x: x + wdt / 2, y: H - padB + 16, "text-anchor": "middle", text: String(c.channel) }));
    });
    svg.appendChild(s("text", { class: "axis-label", x: padL + plotW / 2, y: H - 6, "text-anchor": "middle", text: "2.4 GHz channel" }));
    return svg;
  }
  function niceStep(max) {
    var rough = max / 4;
    var pow = Math.pow(10, Math.floor(Math.log10(rough)));
    var n = rough / pow;
    var m = n <= 1 ? 1 : n <= 2 ? 2 : n <= 5 ? 5 : 10;
    return m * pow;
  }

  function sweepStrip(sg) {
    var freqs = sg.frequencies || [];
    var total = freqs.reduce(function (a, f) { return a + f.observed_s; }, 0) || 1;
    var wrap = h("div", { class: "sweep" });
    freqs.forEach(function (f, i) {
      var share = 100 * f.observed_s / total;
      var track = h("div", { class: "sweep-track", role: "img", "aria-label": f.frequency_mhz + " MHz listened " + fmtSecs(f.observed_s) });
      // Width is set through SVG geometry rather than inline styles (CSP forbids style attributes).
      var bar = s("svg", { viewBox: "0 0 100 26", preserveAspectRatio: "none", width: "100%", height: "26", "aria-hidden": "true" });
      bar.setAttribute("class", "sweep-svg");
      bar.appendChild(s("rect", { x: 0, y: 0, width: share.toFixed(2), height: 26, fill: "var(--chart-bar)", opacity: "0.55" }));
      bar.appendChild(s("rect", { x: 0, y: 21, width: Math.max(0, Math.min(100, f.occupancy_pct)).toFixed(2), height: 5, fill: "var(--orange)" }));
      track.appendChild(bar);
      track.appendChild(h("span", { class: "sweep-text", text: fmtSecs(f.observed_s) + " · " + share.toFixed(0) + "% · occupancy " + f.occupancy_pct + "%" }));
      wrap.appendChild(h("div", { class: "sweep-row" }, [
        h("div", { class: "sweep-freq" }, [f.frequency_mhz + " MHz", h("small", { text: f.bursts + " bursts" }), h("small", { text: "floor " + f.noise_floor_dbm + " dBm" })]),
        track
      ]));
      var gap = (sg.gaps || [])[i];
      if (gap) {
        wrap.appendChild(h("div", { class: "sweep-gap" }, [
          h("span", { text: "gap" }),
          h("span", { class: "g", text: gap.from + " → " + gap.to + " MHz: " + gap.gap_ms + " ms (" + (gap.reason === "cycle_overrun" ? "cycle overrun" : "retune") + ")" })
        ]));
      }
    });
    return wrap;
  }

  // ---------------------------------------------------------------- System
  function renderSystem() {
    var root = $("view-system");
    clear(root);
    var sess = session();
    var hp = sess.health || {};
    var st = hp.storage || {};
    root.appendChild(h("div", { class: "section-head" }, [
      h("h1", { class: "section-title", id: "system-title", text: "Baselines & pocket health" }),
      h("span", { class: "ro-badge", text: "Read-only dashboard" })
    ]));

    var idxPct = st.incident_index_reserved_mb ? 100 * st.incident_index_used_mb / st.incident_index_reserved_mb : 0;
    var ringPct = st.capture_ring_limit_mb ? 100 * st.capture_ring_used_mb / st.capture_ring_limit_mb : 0;
    root.appendChild(h("div", { class: "card" }, [
      h("h2", { class: "card-title", text: "Pocket health" }),
      h("div", { class: "health-grid" }, [
        healthItem("Battery", (hp.battery_pct !== undefined ? hp.battery_pct + "%" : "n/a"), hp.charging ? "Charging" : "On battery", meter(hp.battery_pct || 0, "fg-ok")),
        healthItem("Chip temperature", hp.soc_temp_c !== undefined ? hp.soc_temp_c.toFixed(1) + " °C" : "n/a", "Main processor (SoC)"),
        healthItem("Battery temperature", hp.battery_temp_c !== undefined ? hp.battery_temp_c.toFixed(1) + " °C" : "n/a", "Battery cell"),
        healthItem("Sensors", String((sess.sensors || []).filter(function (x) { return x.state === "ok"; }).length) + " of " + (sess.sensors || []).length + " active", (sess.sensors || []).filter(function (x) { return x.state !== "ok"; }).map(function (x) { return x.name + " " + x.state; }).join(", ") || "All reporting")
      ]),
      h("div", { class: "health-grid" }, [
        healthItem("Incident index (reserved)", (st.incident_index_used_mb || 0) + " of " + (st.incident_index_reserved_mb || 0) + " MB", "SQLite in WAL mode, reserved headroom", meter(idxPct, "fg-ok")),
        healthItem("Raw capture ring buffer", (st.capture_ring_used_mb || 0) + " of " + (st.capture_ring_limit_mb || 0) + " MB", (st.capture_files_rotated || 0) + " old capture files rotated", meter(ringPct, "fg"))
      ]),
      h("p", { class: "note", text: "Raw captures roll over when the ring buffer fills. The reserved incident index is never deleted by capture rotation." })
    ]));

    var hist = (sess.baseline_history || []).map(function (x) { return { src: "recorded", e: x }; })
      .concat(state.annotations.history.filter(function (x) { return x.session_id === sess.session.session_id; }).map(function (x) { return { src: "local", e: x }; }));
    var list = h("ul", { class: "history" });
    if (!hist.length) list.appendChild(h("li", { class: "muted", text: "No baseline changes yet." }));
    hist.forEach(function (row) {
      var e = row.e;
      list.appendChild(h("li", {}, [
        h("div", { class: "h-top" }, [
          h("span", { text: fmtDateTime(e.at_wall) }),
          h("span", {}, [e.action, row.src === "local" ? " " : null, row.src === "local" ? h("span", { class: "local-tag", text: "local preview" }) : null])
        ]),
        h("div", { class: "h-target", text: e.target }),
        h("div", { class: "h-change", text: "Original: " + e.original }),
        h("div", { class: "h-change", text: "Now: " + e.updated }),
        e.note ? h("div", { class: "h-change", text: "Note: " + e.note }) : null
      ]));
    });
    root.appendChild(h("div", { class: "card" }, [
      h("h2", { class: "card-title", text: "Baseline change history" }),
      h("p", { class: "small muted", text: "Every time something is marked expected or added to a baseline, it is logged here. Original classifications are kept, never silently overwritten." }),
      list
    ]));

    root.appendChild(h("div", { class: "card" }, [
      h("h2", { class: "card-title", text: "Display & preview" }),
      h("div", { class: "btn-row" }, [
        h("button", { type: "button", class: "btn", id: "theme-toggle-2", text: currentTheme() === "dark" ? "Switch to light theme" : "Switch to dark theme", on: { click: toggleTheme } }),
        h("button", { type: "button", class: "btn", text: "Reset demo annotations", on: { click: function () {
          state.annotations = { expected: {}, saved: {}, notes: {}, history: [] };
          saveAnnotations();
          renderSystem();
          toast("Local preview annotations cleared");
        } } })
      ]),
      h("p", { class: "local-note", text: "Marks, saved items and field notes are stored only in this browser (local preview). Nothing is written to the device." })
    ]));
  }
  function healthItem(label, value, sub, extra) {
    return h("div", { class: "health-item" }, [h("div", { class: "health-label", text: label }), h("div", { class: "health-value", text: value }), extra || null, h("div", { class: "small muted", text: sub || "" })]);
  }
  function meter(pct, cls) {
    pct = Math.max(0, Math.min(100, pct || 0));
    var svg = s("svg", { viewBox: "0 0 100 8", preserveAspectRatio: "none", "aria-hidden": "true" }, [
      s("rect", { class: "bg", x: 0, y: 0, width: 100, height: 8 }),
      s("rect", { class: cls, x: 0, y: 0, width: pct.toFixed(1), height: 8 })
    ]);
    return h("div", { class: "meter", role: "meter", "aria-valuemin": "0", "aria-valuemax": "100", "aria-valuenow": String(Math.round(pct)) }, svg);
  }

  // ---------------------------------------------------------------- Drawer
  function openDrawer(key, from) {
    var it = findItem(key);
    if (!it) return;
    state.drawerKey = key;
    state.lastFocus = from || document.activeElement;
    var body = $("drawer-body");
    clear(body);
    $("drawer-kicker").textContent = it.kind === "incident" ? "Grouped incident" : it.kind === "bookmark" ? "Field bookmark" : it.kind === "manual_pin" ? "Manual pin" : "Raw observation";
    if (it.kind === "manual_pin") renderManualPinDetail(body, it);
    else if (it.kind === "bookmark") renderBookmarkDetail(body, it);
    else renderDetail(body, it);
    $("drawer").hidden = false;
    $("drawer-backdrop").hidden = false;
    document.body.classList.add("drawer-open");
    $("drawer-close").focus();
    body.scrollTop = 0;
  }
  function closeDrawer() {
    $("drawer").hidden = true;
    $("drawer-backdrop").hidden = true;
    document.body.classList.remove("drawer-open");
    state.drawerKey = null;
    if (state.lastFocus && state.lastFocus.focus) state.lastFocus.focus();
  }
  function refreshDrawer() {
    if (!state.drawerKey) return;
    var key = state.drawerKey, focus = state.lastFocus;
    openDrawer(key, focus);
  }

  function renderBookmarkDetail(body, it) {
    body.appendChild(h("h2", { class: "d-title", id: "drawer-title", text: "Field bookmark" }));
    body.appendChild(h("div", { class: "d-sub" }, [h("span", { text: fmtTime(it.wall) }), h("span", { text: "Double-press of the pocket button" })]));
    body.appendChild(h("p", { class: "saved-note", text: it.label }));
    var sess = session();
    var near = incidentItems(sess).concat(rawItems(sess)).filter(function (x) { return Math.abs(x.host_ms - it.host_ms) <= 90000; })
      .sort(function (a, b) { return a.host_ms - b.host_ms; });
    body.appendChild(h("div", { class: "d-block" }, [
      h("h3", { text: "Within 90 seconds" }),
      h("div", { class: "obs-list" }, near.length ? near.map(obsButton) : [h("p", { class: "small muted", text: "Nothing recorded nearby." })])
    ]));
  }

  function obsButton(x) {
    return h("button", { type: "button", class: "obs-item u-" + x.urgency, on: { click: function () { openDrawer(x.key, state.lastFocus); } } }, [
      h("div", { class: "incident-title", text: x.title }),
      h("div", { class: "incident-meta" }, [h("span", { class: "radio-tag", text: RADIO_NAME[x.radio] }), h("span", { text: fmtTime(x.wall) }), x.kind === "incident" ? h("span", { text: "incident" }) : h("span", { class: "mono", text: x.event_type })]),
      pills(x.urgency, x.confidence, true)
    ]);
  }

  function renderDetail(body, it) {
    var sess = session();
    var ann = state.annotations;
    var events = it.indexes.map(function (i) { return sess.events[i]; }).filter(Boolean);
    var first = events[0];
    var colL = h("div", { class: "d-col" });
    var colR = h("div", { class: "d-col" });

    // Header: blunt headline + separate Urgency and Confidence
    var sub = [h("span", { class: "radio-tag", text: RADIO_NAME[it.radio] }), h("span", { text: fmtDateTime(it.wall) })];
    if (it.place) sub.push(h("span", { text: it.place }));
    if (locationMode() !== "off") {
      var iloc = itemLocation(sess, it);
      if (iloc && iloc.label && iloc.label !== it.place) sub.push(h("span", { class: "loc-tag", text: "Stop: " + iloc.label + (locationMode() === "coordinates" && iloc.lat !== null ? "" : " (label)") }));
    }
    var dsubj = subjectOf(sess, it);
    if (dsubj) sub.push(h("span", { class: "subject", text: dsubj }));
    if (first) sub.push(h("span", { class: "mono", text: first.sensor_id }));
    sub.push(h("span", { class: "mono", text: it.event_type }));
    body.appendChild(h("div", { class: "d-header" }, [
      h("h2", { class: "d-title", id: "drawer-title", text: it.title }),
      h("div", { class: "d-sub" }, sub),
      h("div", { class: "score-row" }, [
        h("div", { class: "score u-" + it.urgency }, [urgencyPill(it.urgency), h("span", { class: "small muted", text: URGENCY_WORD[it.urgency] })]),
        h("div", { class: "score" }, [confidencePill(it.confidence), h("span", { class: "small muted", text: CONFIDENCE_WORD[it.confidence] })])
      ]),
      it.urgency === "red" ? h("p", { class: "note", text: "Red means investigate soon. It does not automatically mean a confirmed attack." }) : null
    ]));

    // Left column: why + measurements
    var ovi = it.inc ? it.inc.observed_vs_inferred : (first ? first.classification.observed_vs_inferred : "observed");
    var why = h("ul", { class: "why-list u-" + it.urgency });
    (it.reasons || []).forEach(function (r) {
      why.appendChild(h("li", {}, [h("span", { class: "tick", "aria-hidden": "true", text: "•" }), h("span", { text: r })]));
    });
    colL.appendChild(h("div", { class: "d-block" }, [
      h("h3", { text: "Why it was flagged" }),
      why,
      h("p", { class: "small muted", text: ovi === "inferred" ? "Classification is inferred from several observations grouped together." : "Based on directly observed protocol or signal behavior." })
    ]));

    var measEvent = first;
    if (measEvent) {
      var dl = h("dl", { class: "kv" });
      var ctx = measEvent.radio_context || {};
      Object.keys(ctx).forEach(function (k) { dl.appendChild(h("dt", { class: "mono", text: k })); dl.appendChild(h("dd", { text: plain(ctx[k]) })); });
      Object.keys(measEvent.measurements || {}).forEach(function (k) {
        dl.appendChild(h("dt", { class: "mono", text: k }));
        dl.appendChild(h("dd", { text: plain(measEvent.measurements[k]) }));
      });
      dl.appendChild(h("dt", { class: "mono", text: "monotonic_ms" }));
      dl.appendChild(h("dd", { text: String(measEvent.monotonic_ms) + (hostMs(sess, measEvent) !== measEvent.monotonic_ms ? " (sensor clock; host-normalized " + hostMs(sess, measEvent) + ")" : "") }));
      colL.appendChild(h("div", { class: "d-block" }, [h("h3", { text: "Measurements" }), dl]));
    }

    // Right column: chart, sightings, related observations, raw NDJSON
    var chart = detailChart(sess, it, events);
    if (chart) colR.appendChild(chart);

    var rawText = events.map(function (e) { return JSON.stringify(e, null, 2); }).join("\n");
    var pre = h("pre", { class: "raw" });
    pre.textContent = rawText;
    colR.appendChild(h("details", { class: "d-block", open: true }, [
      h("summary", { text: "Raw NDJSON event" + (events.length > 1 ? "s (" + events.length + ")" : "") }),
      pre
    ]));


        if (it.radio === "ble") {
      var sight = bleHistory(sess, events);
      if (sight) colL.appendChild(sight);
    }

    if (it.kind === "incident") {
      var raws = rawItems(sess).filter(function (x) { return it.indexes.indexOf(x.index) >= 0; });
      colL.appendChild(h("div", { class: "d-block" }, [
        h("h3", { text: "Observations in this incident (" + raws.length + ")" }),
        h("div", { class: "obs-list" }, raws.map(obsButton))
      ]));
    } else {
      var parent = incidentItems(sess).filter(function (x) { return x.indexes.indexOf(it.index) >= 0; })[0];
      if (parent) colL.appendChild(h("div", { class: "d-block" }, [h("h3", { text: "Part of incident" }), h("div", { class: "obs-list" }, [obsButton(parent)])]));
    }

    body.appendChild(h("div", { class: "d-cols" }, [colL, colR]));

    // Research controls
    var expected = !!ann.expected[it.key];
    var saved = !!ann.saved[it.key];
    var noteBox = h("textarea", { class: "note-input", id: "note-input", "aria-label": "Field note", placeholder: "Add a field note…", maxlength: "2000" });
    noteBox.value = ann.notes[it.key] || "";
    body.appendChild(h("div", { class: "d-block d-tools" }, [
      h("h3", { text: "Research tools" }),
      h("div", { class: "btn-row" }, [
        h("button", { type: "button", class: "btn" + (expected ? " btn-on" : ""), "aria-pressed": expected ? "true" : "false", text: expected ? "Marked as expected ✓" : "Mark as expected", on: { click: function () { toggleExpected(it); } } }),
        h("button", { type: "button", class: "btn" + (saved ? " btn-on" : ""), "aria-pressed": saved ? "true" : "false", text: saved ? "Saved for research ✓" : "Save for later research", on: { click: function () { toggleSaved(it); } } }),
        h("button", { type: "button", class: "btn", text: "Download JSON evidence", on: { click: function () { downloadEvidence(sess, it, events); } } })
      ]),
      expected ? h("p", { class: "small muted", text: "Marked expected. The original classification (" + cap(it.urgency) + " / " + cap(it.confidence) + ") is kept and the change is logged in baseline history." }) : null,
      ann.notes[it.key] ? h("div", { class: "saved-note", text: ann.notes[it.key] }) : null,
      noteBox,
      h("div", { class: "btn-row" }, [
        h("button", { type: "button", class: "btn", text: "Save note", on: { click: function () {
          var v = noteBox.value.trim();
          if (v) ann.notes[it.key] = v; else delete ann.notes[it.key];
          saveAnnotations();
          toast(v ? "Field note saved locally" : "Field note cleared");
          refreshDrawer();
          renderView(state.view);
        } } })
      ]),
      h("p", { class: "local-note", text: "Local preview: these choices stay in this browser and are not sent to the device." })
    ]));
  }

  function plain(v) {
    if (v === null || v === undefined) return "null";
    if (Array.isArray(v)) return v.map(plain).join(", ");
    if (typeof v === "object") return JSON.stringify(v);
    return String(v);
  }

  function toggleExpected(it) {
    var ann = state.annotations;
    var sess = session();
    if (ann.expected[it.key]) {
      delete ann.expected[it.key];
      ann.history.push({ session_id: sess.session.session_id, at_wall: new Date().toISOString(), target: it.title, action: "Removed expected mark", original: cap(it.urgency) + " / " + cap(it.confidence) + " - " + it.event_type, updated: "Shown as originally classified", note: "" });
      toast("Expected mark removed (logged)");
    } else {
      ann.expected[it.key] = true;
      ann.history.push({ session_id: sess.session.session_id, at_wall: new Date().toISOString(), target: it.title + (it.place ? " (" + it.place + ")" : ""), action: "Marked as expected / added to baseline", original: cap(it.urgency) + " / " + cap(it.confidence) + " - " + it.event_type, updated: "Treated as expected from now on; original kept", note: ann.notes[it.key] || "" });
      toast("Marked as expected and logged");
    }
    saveAnnotations();
    refreshDrawer();
    renderView(state.view);
  }
  function toggleSaved(it) {
    var ann = state.annotations;
    if (ann.saved[it.key]) { delete ann.saved[it.key]; toast("Removed from saved"); }
    else { ann.saved[it.key] = true; toast("Saved for later research"); }
    saveAnnotations();
    refreshDrawer();
    renderView(state.view);
  }

  function downloadEvidence(sess, it, events) {
    var slice = {
      exported_from: "Project Krestel dashboard",
      is_example_data: !!(sess.is_example_data || state.source === "demo"),
      session: sess.session,
      item: { kind: it.kind, headline: it.title, event_type: it.event_type, urgency: it.urgency, confidence: it.confidence, reasons: it.reasons },
      local_preview_annotations: {
        marked_expected: !!state.annotations.expected[it.key],
        saved_for_research: !!state.annotations.saved[it.key],
        field_note: state.annotations.notes[it.key] || null
      },
      raw_ndjson: events
    };
    var strip = !(state.config && state.config.location && state.config.location.strip_export === false);
    slice.location_privacy = { coordinates_stripped: strip, note: strip ? "GPS coordinates (lat, lon, accuracy_m) removed for sharing. Stop labels kept." : "GPS coordinates included because 'Strip GPS coordinates on JSON export' is off." };
    if (strip) slice = stripCoordinates(slice);
    var blob = new Blob([JSON.stringify(slice, null, 2)], { type: "application/json" });
    var url = URL.createObjectURL(blob);
    var a = h("a", { href: url, download: "krestel-evidence-" + (it.kind === "incident" ? it.inc.id : "obs-" + it.index) + ".json" });
    document.body.appendChild(a);
    a.click();
    document.body.removeChild(a);
    setTimeout(function () { URL.revokeObjectURL(url); }, 1000);
    toast(strip ? "Evidence downloaded (GPS coordinates stripped)" : "Evidence downloaded (GPS coordinates included)");
  }

  function bleHistory(sess, events) {
    var addr = null;
    events.forEach(function (e) { if (!addr && e.measurements && e.measurements.address) addr = e.measurements.address; });
    if (!addr) return null;
    var rows = sess.events.filter(function (e) { return e.sensor_id === "esp32-ble0" && e.measurements && (e.measurements.address === addr || e.measurements.previous_address === addr); });
    if (!rows.length) return null;
    return h("div", { class: "d-block" }, [
      h("h3", { text: "Sighting history" }),
      h("div", { class: "table-wrap" }, h("table", {}, [
        h("thead", {}, h("tr", {}, [h("th", { text: "Time" }), h("th", { text: "What" }), h("th", { class: "num", text: "Sightings" }), h("th", { class: "num", text: "RSSI" })])),
        h("tbody", {}, rows.map(function (e) {
          return h("tr", {}, [
            h("td", { text: fmtTime(wallFor(sess, e)) }),
            h("td", { text: headline(e.classification.event_type, e.confidence) }),
            h("td", { class: "num", text: e.measurements.sightings !== undefined ? String(e.measurements.sightings) : "-" }),
            h("td", { class: "num", text: e.measurements.rssi_dbm !== undefined ? e.measurements.rssi_dbm + " dBm" : "-" })
          ]);
        }))
      ])),
      h("p", { class: "small muted", text: "An unfamiliar Bluetooth device is an observation, not proof of tracking." })
    ]);
  }

  // ---------------------------------------------------------------- Charts (inline SVG)
  function detailChart(sess, it, events) {
    var series = it.inc && it.inc.series;
    if (!series && it.kind === "observation") series = seriesFromEvent(it, events[0]);
    if (!series) return null;
    var svg;
    var legend = [];
    if (series.bars) {
      svg = barChart(series);
      legend.push(h("span", {}, [h("i", { class: "swatch sw-bar" }), series.label]));
    } else {
      svg = lineChart(series);
      legend.push(h("span", {}, [h("i", { class: "swatch " + (series.kind === "subghz" ? "sw-bar-2" : "sw-bar") }), series.label]));
      if (series.legend) legend.push(h("span", {}, [h("i", { class: "swatch sw-bar-2" }), series.legend[1]]));
      if (series.kind === "subghz") legend.push(h("span", {}, [h("i", { class: "swatch sw-noise" }), "Dashed: local noise floor"]));
    }
    return h("div", { class: "d-block" }, [
      h("h3", { text: series.label }),
      h("div", { class: "chart-wrap" }, svg),
      h("div", { class: "legend" }, legend)
    ]);
  }

  function seriesFromEvent(it, e) {
    if (!e) return null;
    var m = e.measurements || {};
    if (it.radio === "subghz" && typeof m.noise_floor_dbm === "number") {
      var nf = m.noise_floor_dbm, pk = m.rssi_peak_dbm, dur = (m.burst_ms || 10) / 1000;
      var pts = [[0, nf - 1], [0.8, nf], [1.0, pk], [1.0 + dur, pk - 4], [1.2 + dur, nf], [2 + dur, nf - 1]];
      var reps = m.repeats_in_window || 1;
      for (var r = 1; r < Math.min(reps, 4); r++) {
        var off = r * (2.2 + dur);
        pts.push([off, nf], [off + 0.2, pk], [off + 0.2 + dur, pk - 4], [off + 0.4 + dur, nf]);
      }
      pts.sort(function (a, b) { return a[0] - b[0]; });
      return { kind: "subghz", label: "Signal vs. noise floor (sketch from burst measurements)", unit: "dBm", noise_floor_dbm: nf, points: pts };
    }
    return null;
  }

  function lineChart(series) {
    var W = 520, H = 220, padL = 40, padR = 12, padT = 16, padB = 32;
    var pts = series.points || [];
    var two = pts.length && pts[0].length > 2 && series.legend;
    var xs = pts.map(function (p) { return p[0]; });
    var ys = [];
    pts.forEach(function (p) { ys.push(p[1]); if (two && p[2] !== 0) ys.push(p[2]); });
    if (typeof series.noise_floor_dbm === "number") ys.push(series.noise_floor_dbm);
    var xmin = Math.min.apply(null, xs), xmax = Math.max.apply(null, xs);
    var ymin = Math.min.apply(null, ys), ymax = Math.max.apply(null, ys);
    var pad = Math.max(2, (ymax - ymin) * 0.12);
    ymin -= pad; ymax += pad;
    if (xmax === xmin) xmax = xmin + 1;
    var X = function (v) { return padL + (v - xmin) / (xmax - xmin) * (W - padL - padR); };
    var Y = function (v) { return padT + (ymax - v) / (ymax - ymin) * (H - padT - padB); };
    var svg = s("svg", { class: "chart", viewBox: "0 0 " + W + " " + H, role: "img", "aria-label": series.label });
    for (var i = 0; i <= 4; i++) {
      var v = ymin + (ymax - ymin) * i / 4;
      svg.appendChild(s("line", { class: "grid", x1: padL, x2: W - padR, y1: Y(v), y2: Y(v) }));
      svg.appendChild(s("text", { class: "axis-label", x: padL - 6, y: Y(v) + 4, "text-anchor": "end", text: v.toFixed(0) }));
    }
    if (typeof series.noise_floor_dbm === "number") {
      svg.appendChild(s("line", { class: "noise", x1: padL, x2: W - padR, y1: Y(series.noise_floor_dbm), y2: Y(series.noise_floor_dbm) }));
    }
    function path(idx, cls, dotCls, skipZero) {
      var d = "", started = false;
      pts.forEach(function (p) {
        if (skipZero && p[idx] === 0) { started = false; return; }
        d += (started ? " L" : " M") + X(p[0]).toFixed(1) + " " + Y(p[idx]).toFixed(1);
        started = true;
      });
      svg.appendChild(s("path", { class: cls, d: d.trim() }));
      pts.forEach(function (p) {
        if (skipZero && p[idx] === 0) return;
        svg.appendChild(s("circle", { class: dotCls, cx: X(p[0]).toFixed(1), cy: Y(p[idx]).toFixed(1), r: 2.6 }));
      });
    }
    path(1, series.kind === "subghz" ? "line line-2" : "line", series.kind === "subghz" ? "dot dot-2" : "dot", false);
    if (two) path(2, "line line-2", "dot dot-2", true);
    if (series.kind !== "subghz" && series.kind !== "ble") {
      svg.appendChild(s("line", { class: "marker", x1: X(0), x2: X(0), y1: padT, y2: H - padB }));
      svg.appendChild(s("text", { class: "axis-label", x: X(0) + 4, y: padT + 10, text: "flagged" }));
    }
    [xmin, (xmin + xmax) / 2, xmax].forEach(function (v, i) {
      svg.appendChild(s("text", { class: "axis-label", x: X(v), y: H - padB + 16, "text-anchor": i === 0 ? "start" : i === 2 ? "end" : "middle", text: (v > 0 ? "+" : "") + (Math.round(v * 10) / 10) + "s" }));
    });
    svg.appendChild(s("text", { class: "axis-label", x: padL - 8, y: 11, "text-anchor": "end", text: series.unit || "" }));
    return svg;
  }

  function barChart(series) {
    var W = 520, H = 210, padL = 36, padR = 10, padT = 16, padB = 44;
    var bars = series.bars;
    var max = Math.max.apply(null, bars.map(function (b) { return b[1]; }).concat([1]));
    var top = Math.ceil(max * 1.15);
    var svg = s("svg", { class: "chart", viewBox: "0 0 " + W + " " + H, role: "img", "aria-label": series.label });
    var plotH = H - padT - padB, plotW = W - padL - padR;
    for (var i = 0; i <= 3; i++) {
      var v = top * i / 3, y = padT + plotH - (v / top) * plotH;
      svg.appendChild(s("line", { class: "grid", x1: padL, x2: W - padR, y1: y, y2: y }));
      svg.appendChild(s("text", { class: "axis-label", x: padL - 6, y: y + 4, "text-anchor": "end", text: String(Math.round(v)) }));
    }
    var bw = plotW / bars.length;
    bars.forEach(function (b, i) {
      var bh = (b[1] / top) * plotH;
      var x = padL + i * bw + bw * 0.2, wdt = bw * 0.6;
      svg.appendChild(s("rect", { class: "bar", x: x, y: padT + plotH - bh, width: wdt, height: bh, rx: 3 }));
      svg.appendChild(s("text", { x: x + wdt / 2, y: padT + plotH - bh - 4, "text-anchor": "middle", text: String(b[1]) }));
      var lbl = String(b[0]);
      var t = s("text", { class: "axis-label", x: x + wdt / 2, y: H - padB + 16, "text-anchor": "middle", text: lbl.length > 9 ? lbl.slice(0, 8) + "…" : lbl });
      if (lbl.length > 9) t.appendChild(s("title", { text: lbl }));
      svg.appendChild(t);
    });
    return svg;
  }


  // ---------------------------------------------------------------- Config (local preview)
  // Settings live only in this browser. Nothing here is sent to the device, and no
  // setting can unlock transmit, active scanning, or any non-passive feature.
  var CONFIG_KEY = "krestel.config.preview.v1";
  var NICK_MAX = 28;
  var DEFAULT_CONFIG = {
    version: 1,
    nickname: "Krestel",
    accent: "teal",
    alert_profile: "aggressive",
    stealth_mode: false,
    auto_bookmark_red: true,
    modules: { cellular: true, wifi: true, subghz: true, ble: true },
    cell: { watch_2g3g: true, single_indicator_warnings: true },
    wifi: { profile: "weighted_1_6_11", dwell_ms: 250 },
    subghz: { bands: { "315": true, "433.92": true, "868": true, "915": true }, dwell_ms: 600, sensitivity_433: "low_moderate" },
    ble: { persistence_min: 30, track_rotation: true, ad_rate_watch: true },
    storage: { ring_limit_mb: 2048, retention_days: 14 },
    location: { mode: "coordinates", strip_export: true }
  };
  var ACCENTS = [["teal", "Teal"], ["blue", "Blue"], ["amber", "Amber"], ["purple", "Purple"]];
  var PROFILES = {
    quiet: "Quiet Travel: only significant anomalies (Orange and Red) get your attention in the field. Everything else is still recorded for later.",
    balanced: "Balanced: unusual activity shows up as Yellow notes, and significant anomalies stand out. A good everyday middle ground.",
    aggressive: "Aggressive Field: every unusual observation is surfaced right away, even single clues with low confidence. The Project Krestel default."
  };
  var WIFI_PROFILES = {
    weighted_1_6_11: "1/6/11 weighted",
    all_equal: "All 2.4 GHz equal",
    only_1_6_11: "Channels 1/6/11 only"
  };
  var SENS_433 = { extra_quiet: "Extra quiet", low_moderate: "Low-to-moderate", curious: "Curious" };
  var PERSIST = [[15, "15 min"], [30, "30 min"], [60, "60 min"], [240, "4 hours"]];
  var RETENTION = [3, 7, 14, 30];
  var BANDS = ["315", "433.92", "868", "915"];

  function clone(o) { return JSON.parse(JSON.stringify(o)); }
  function pick(v, allowed, dflt) { return allowed.indexOf(v) >= 0 ? v : dflt; }
  function bool(v, dflt) { return typeof v === "boolean" ? v : dflt; }
  function clampInt(v, lo, hi, step, dflt) {
    v = Number(v);
    if (!isFinite(v)) return dflt;
    v = Math.round((v - lo) / step) * step + lo;
    return Math.max(lo, Math.min(hi, v));
  }
  function cleanNickname(v) {
    if (typeof v !== "string") return DEFAULT_CONFIG.nickname;
    // Drop control characters; everything else is kept and only ever shown via textContent.
    v = v.replace(/[\u0000-\u001f\u007f]/g, "").slice(0, NICK_MAX);
    return v;
  }
  // Validate any stored/imported object field by field; unknown or bad values fall back to defaults.
  function validateConfig(raw) {
    var d = DEFAULT_CONFIG;
    var c = clone(d);
    if (!raw || typeof raw !== "object") return c;
    var o = raw.config && typeof raw.config === "object" && raw.nickname === undefined ? raw.config : raw;
    if (typeof o.nickname === "string") c.nickname = cleanNickname(o.nickname);
    c.accent = pick(o.accent, ACCENTS.map(function (a) { return a[0]; }), d.accent);
    c.alert_profile = pick(o.alert_profile, Object.keys(PROFILES), d.alert_profile);
    c.stealth_mode = bool(o.stealth_mode, d.stealth_mode);
    c.auto_bookmark_red = bool(o.auto_bookmark_red, d.auto_bookmark_red);
    ["cellular", "wifi", "subghz", "ble"].forEach(function (k) { c.modules[k] = bool(o.modules && o.modules[k], d.modules[k]); });
    c.cell.watch_2g3g = bool(o.cell && o.cell.watch_2g3g, d.cell.watch_2g3g);
    c.cell.single_indicator_warnings = bool(o.cell && o.cell.single_indicator_warnings, d.cell.single_indicator_warnings);
    c.wifi.profile = pick(o.wifi && o.wifi.profile, Object.keys(WIFI_PROFILES), d.wifi.profile);
    c.wifi.dwell_ms = clampInt(o.wifi && o.wifi.dwell_ms, 100, 1000, 50, d.wifi.dwell_ms);
    BANDS.forEach(function (b) { c.subghz.bands[b] = bool(o.subghz && o.subghz.bands && o.subghz.bands[b], d.subghz.bands[b]); });
    c.subghz.dwell_ms = clampInt(o.subghz && o.subghz.dwell_ms, 150, 1500, 50, d.subghz.dwell_ms);
    c.subghz.sensitivity_433 = pick(o.subghz && o.subghz.sensitivity_433, Object.keys(SENS_433), d.subghz.sensitivity_433);
    c.ble.persistence_min = pick(Number(o.ble && o.ble.persistence_min), PERSIST.map(function (p) { return p[0]; }), d.ble.persistence_min);
    c.ble.track_rotation = bool(o.ble && o.ble.track_rotation, d.ble.track_rotation);
    c.ble.ad_rate_watch = bool(o.ble && o.ble.ad_rate_watch, d.ble.ad_rate_watch);
    c.storage.ring_limit_mb = clampInt(o.storage && o.storage.ring_limit_mb, 512, 3072, 256, d.storage.ring_limit_mb);
    c.storage.retention_days = pick(Number(o.storage && o.storage.retention_days), RETENTION, d.storage.retention_days);
    c.location.mode = pick(o.location && o.location.mode, LOCATION_MODES.map(function (m) { return m[0]; }), d.location.mode);
    c.location.strip_export = bool(o.location && o.location.strip_export, d.location.strip_export);
    return c;
  }
  function loadConfig() {
    try {
      var raw = localStorage.getItem(CONFIG_KEY);
      return validateConfig(raw ? JSON.parse(raw) : null);
    } catch (e) { return clone(DEFAULT_CONFIG); }
  }
  function saveConfig() {
    try { localStorage.setItem(CONFIG_KEY, JSON.stringify(state.config)); } catch (e) { /* ignore */ }
  }
  function displayName() { var n = state.config.nickname.trim(); return n || DEFAULT_CONFIG.nickname; }
  function applyIdentity() {
    var name = displayName();
    var b = $("brand-name");
    if (b) { b.textContent = name; b.title = name; }
    var hn = document.querySelector("#hero-nick .hero-device");
    if (hn) hn.textContent = name;
    document.documentElement.setAttribute("data-accent", state.config.accent);
    document.title = name + " - Project Krestel Connections Check";
  }
  function moduleOn(radio) { return state.config.modules[radio] !== false; }
  function configChanged(msg) {
    saveConfig();
    applyIdentity();
    state.configSavedAt = new Date();
    if (msg) toast(msg);
  }

  function lockIcon() {
    return s("svg", { class: "lock-ico", viewBox: "0 0 16 16", "aria-hidden": "true", focusable: "false" }, [
      s("rect", { x: 3, y: 7, width: 10, height: 7, rx: 1.5 }),
      s("path", { d: "M5.5 7V5a2.5 2.5 0 0 1 5 0v2" })
    ]);
  }
  function rxBadge(text) {
    return h("span", { class: "rx-badge" }, [lockIcon(), text || "Receive-only"]);
  }

  // Switch control. Locked switches are disabled and can never be changed from the UI.
  function switchEl(opts) {
    var b = h("button", {
      type: "button", role: "switch", class: "switch" + (opts.locked ? " is-locked" : ""),
      "aria-checked": opts.on ? "true" : "false", "aria-label": opts.label, id: opts.id || null
    });
    if (opts.locked) { b.disabled = true; b.setAttribute("aria-disabled", "true"); }
    else b.addEventListener("click", function () { opts.onChange(!(b.getAttribute("aria-checked") === "true")); });
    return b;
  }
  function cfgRow(title, sub, control, opts) {
    opts = opts || {};
    return h("div", { class: "cfg-row" }, [
      h("div", { class: "cfg-row-text" }, [
        h("div", { class: "cfg-row-title" }, [opts.lock ? lockIcon() : null, typeof title === "string" ? h("span", { text: title }) : title]),
        sub ? h("div", { class: "cfg-row-sub", text: sub }) : null
      ]),
      control
    ]);
  }
  function choice(options, current, onPick, label, extraClass) {
    return h("div", { class: "seg-choice " + (extraClass || ""), role: "group", "aria-label": label }, options.map(function (o) {
      return h("button", {
        type: "button", "aria-pressed": String(o[0]) === String(current) ? "true" : "false",
        on: { click: function () { onPick(o[0]); } }
      }, o[2] ? [o[2], o[1]] : o[1]);
    }));
  }
  function rangeField(id, label, min, max, step, value, unit, onInput, help) {
    var out = h("output", { class: "range-value", for: id, text: value + " " + unit });
    var inp = h("input", { type: "range", id: id, min: min, max: max, step: step, "aria-label": label });
    inp.value = String(value);
    inp.addEventListener("input", function () {
      var v = Number(inp.value);
      out.textContent = v + " " + unit;
      onInput(v, false);
    });
    inp.addEventListener("change", function () { onInput(Number(inp.value), true); });
    return h("div", { class: "cfg-field" }, [
      h("label", { class: "cfg-label", for: id, text: label }),
      h("div", { class: "range-row" }, [inp, out]),
      h("div", { class: "range-ends" }, [h("span", { text: min + " " + unit }), h("span", { text: max + " " + unit })]),
      help ? h("div", { class: "cfg-help", text: help }) : null
    ]);
  }
  function selectField(id, label, options, current, onChange, help) {
    var sel = h("select", { id: id, class: "cfg-select" }, options.map(function (o) {
      var op = h("option", { value: o[0], text: o[1] });
      if (String(o[0]) === String(current)) op.selected = true;
      return op;
    }));
    sel.addEventListener("change", function () { onChange(sel.value); });
    return h("div", { class: "cfg-field" }, [
      h("label", { class: "cfg-label", for: id, text: label }),
      sel,
      help ? h("div", { class: "cfg-help", text: help }) : null
    ]);
  }

  // Re-render the Config tab but keep keyboard focus on the control that changed.
  function rerenderConfig() {
    var active = document.activeElement;
    var id = active && active.id;
    renderConfig();
    if (id) { var el = $(id); if (el) el.focus({ preventScroll: true }); }
  }

  function renderConfig() {
    var root = $("view-config");
    clear(root);
    var cfg = state.config;

    root.appendChild(h("div", { class: "cfg-head" }, [
      h("div", {}, [
        h("h1", { class: "section-title", id: "config-title", text: "Config" }),
        h("p", { class: "section-sub", text: "Make it yours and choose what each radio listens to." })
      ]),
      h("span", { class: "local-badge", text: "Local preview" })
    ]));
    root.appendChild(h("p", { class: "note", text: "Saved in this browser (preview). On the real hotspot this writes only safe passive settings." }));

    var cols = h("div", { class: "cfg-cols" });
    root.appendChild(cols);

    // ---- Device identity & look
    var nick = h("input", { type: "text", id: "cfg-nickname", class: "cfg-input", maxlength: String(NICK_MAX), autocomplete: "off", spellcheck: "false", placeholder: "Krestel" });
    nick.value = cfg.nickname;
    var count = h("div", { class: "char-count", id: "cfg-nick-count", text: cfg.nickname.length + " / " + NICK_MAX });
    nick.addEventListener("input", function () {
      state.config.nickname = cleanNickname(nick.value);
      count.textContent = nick.value.length + " / " + NICK_MAX;
      configChanged();
    });
    nick.addEventListener("change", function () { toast("Nickname saved in this browser (preview)"); });

    var identity = h("div", { class: "card cfg-card", id: "cfg-identity" }, [
      h("div", { class: "cfg-card-head" }, [h("h2", { class: "card-title", text: "Device identity & look" })]),
      h("div", { class: "cfg-field" }, [
        h("label", { class: "cfg-label", for: "cfg-nickname", text: "Device nickname" }),
        nick, count,
        h("div", { class: "cfg-help", text: "Shown in the top-left corner and on the Overview card. Updates live as you type." })
      ]),
      h("div", { class: "cfg-field" }, [
        h("span", { class: "cfg-label", text: "Theme" }),
        choice([["dark", "Dark"], ["light", "Light"]], currentTheme(), function (t) { setTheme(t); rerenderConfig(); }, "Theme")
      ]),
      h("div", { class: "cfg-field" }, [
        h("span", { class: "cfg-label", text: "Accent color" }),
        choice(ACCENTS.map(function (a) { return [a[0], a[1], h("span", { class: "accent-dot a-" + a[0], "aria-hidden": "true" })]; }), cfg.accent, function (a) {
          state.config.accent = a; configChanged("Accent: " + a); rerenderConfig();
        }, "Accent color", "accent-choice")
      ]),
      h("div", { class: "cfg-field" }, [
        h("span", { class: "cfg-label", text: "Alert profile" }),
        choice([["quiet", "Quiet Travel"], ["balanced", "Balanced"], ["aggressive", "Aggressive Field"]], cfg.alert_profile, function (p) {
          state.config.alert_profile = p; configChanged("Alert profile saved (preview)"); rerenderConfig();
        }, "Alert profile"),
        h("div", { class: "profile-desc", text: PROFILES[cfg.alert_profile] })
      ]),
      h("div", {}, [
        cfgRow("Stealth mode (pocket LCD)", cfg.stealth_mode ? "On: screen dark, pulse on Orange/Red" : "Off: pocket screen shows normally",
          switchEl({ id: "cfg-stealth", on: cfg.stealth_mode, label: "Stealth mode (pocket LCD)", onChange: function (v) { state.config.stealth_mode = v; configChanged(); rerenderConfig(); } })),
        cfgRow("Auto-bookmark Red alerts", "Drops a field bookmark whenever a Red alert is recorded",
          switchEl({ id: "cfg-autobm", on: cfg.auto_bookmark_red, label: "Auto-bookmark Red alerts", onChange: function (v) { state.config.auto_bookmark_red = v; configChanged(); rerenderConfig(); } }))
      ])
    ]);

    // ---- Locked receive-only guarantees
    var locks = [
      ["Receive-Only Lock", "ON (locked in firmware)", true],
      ["Sub-GHz Transmit", "Removed from build", false],
      ["BLE Active Scanning", "OFF (locked passive)", false],
      ["USB Command Interface", "Disabled (one-way out)", false]
    ];
    var lockCard = h("div", { class: "card cfg-card lock-card", id: "cfg-locks" }, [
      h("div", { class: "cfg-card-head" }, [h("h2", { class: "card-title" }, [lockIcon(), " Locked receive-only guarantees"]), rxBadge("Read-only")]),
      h("div", { class: "lock-list" }, locks.map(function (l, i) {
        return cfgRow(l[0], null, h("span", { class: "locked-inline" }, [
          h("span", { class: "lock-value", text: l[1] }),
          switchEl({ id: "cfg-lock-" + i, on: l[2], locked: true, label: l[0] + ": " + l[1] + ", locked" })
        ]), { lock: true });
      })),
      h("p", { class: "note", text: "Project Krestel can turn passive listening on or off per radio, never unlock transmit or attack features." })
    ]);

    // ---- Module toggles
    var mods = h("div", { class: "card cfg-card", id: "cfg-modules" }, [
      h("div", { class: "cfg-card-head" }, [h("h2", { class: "card-title", text: "Radio monitoring" }), h("span", { class: "section-sub", text: "Passive listening only" })]),
      h("div", {}, RADIOS.map(function (r) {
        var on = moduleOn(r.key);
        return cfgRow(h("span", { class: "tune-title" }, [radioIcon(r.key), r.name]), on ? "Listening · " + r.sensor : "Paused in config · history kept · " + r.sensor,
          switchEl({ id: "cfg-mod-" + r.key, on: on, label: r.name + " monitoring", onChange: function (v) {
            state.config.modules[r.key] = v;
            configChanged(r.name + (v ? " listening on" : " paused") + " (preview)");
            rerenderConfig();
          } }));
      })),
      h("p", { class: "cfg-help", text: "Pausing a radio only stops new listening. Every observation already recorded stays available." })
    ]);

    var right = h("div", { class: "cfg-stack" }, [lockCard, mods, locationPrivacyCard(cfg)]);
    cols.appendChild(identity);
    cols.appendChild(right);

    // ---- Per-radio passive tuning
    root.appendChild(h("div", { class: "section-head" }, [
      h("h2", { class: "section-title", text: "Passive tuning" }),
      h("span", { class: "section-sub", text: "Listening schedules and sensitivity, never transmitting" })
    ]));
    var tune = h("div", { class: "tune-grid" });
    root.appendChild(tune);

    function tuneHead(r, sensorNote) {
      return h("div", { class: "cfg-card-head" }, [
        h("h3", { class: "card-title tune-title" }, [radioIcon(r.key), r.name + " tuning"]),
        moduleOn(r.key) ? h("span", { class: "section-sub mono", text: r.sensor }) : h("span", { class: "tune-paused", text: "Paused in config" })
      ]);
    }
    var byKey = {};
    RADIOS.forEach(function (r) { byKey[r.key] = r; });

    // Cell
    tune.appendChild(h("div", { class: "card cfg-card tune-card", id: "cfg-cellular" }, [
      tuneHead(byKey.cellular),
      cfgRow("LTE primary", "Always on while Cell is enabled", h("span", { class: "locked-inline" }, [h("span", { class: "lock-value", text: "On (locked)" }), switchEl({ id: "cfg-cell-lte", on: true, locked: true, label: "LTE primary: always on while Cell is enabled, locked" })]), { lock: true }),
      cfgRow("2G/3G fallback watch", "Keeps watching older networks for forced downgrades where they still exist",
        switchEl({ id: "cfg-cell-23g", on: cfg.cell.watch_2g3g, label: "2G/3G fallback watch", onChange: function (v) { state.config.cell.watch_2g3g = v; configChanged(); rerenderConfig(); } })),
      cfgRow("Single-indicator early warnings", "Warn on one unusual observation instead of waiting for several",
        switchEl({ id: "cfg-cell-single", on: cfg.cell.single_indicator_warnings, label: "Single-indicator early warnings", onChange: function (v) { state.config.cell.single_indicator_warnings = v; configChanged(); rerenderConfig(); } }))
    ]));

    // Wi-Fi
    tune.appendChild(h("div", { class: "card cfg-card tune-card", id: "cfg-wifi" }, [
      tuneHead(byKey.wifi),
      selectField("cfg-wifi-profile", "Channel-priority profile", Object.keys(WIFI_PROFILES).map(function (k) { return [k, WIFI_PROFILES[k]]; }), cfg.wifi.profile, function (v) {
        state.config.wifi.profile = pick(v, Object.keys(WIFI_PROFILES), DEFAULT_CONFIG.wifi.profile); configChanged(); rerenderConfig();
      }, "One radio hops between channels in turn; the profile decides how long it favors each."),
      rangeField("cfg-wifi-dwell", "Channel dwell time", 100, 1000, 50, cfg.wifi.dwell_ms, "ms", function (v, done) {
        state.config.wifi.dwell_ms = clampInt(v, 100, 1000, 50, DEFAULT_CONFIG.wifi.dwell_ms);
        if (done) configChanged(); else saveConfig();
      })
    ]));

    // Sub-GHz
    var bandChecks = h("div", { class: "check-grid" }, BANDS.map(function (b) {
      var cb = h("input", { type: "checkbox", id: "cfg-band-" + b.replace(".", "_") });
      cb.checked = !!cfg.subghz.bands[b];
      cb.addEventListener("change", function () {
        var any = BANDS.some(function (x) { return x !== b && state.config.subghz.bands[x]; });
        if (!cb.checked && !any) { cb.checked = true; toast("Keep at least one Sub-GHz band on, or pause Sub-GHz"); return; }
        state.config.subghz.bands[b] = cb.checked;
        configChanged();
      });
      return h("label", { class: "check", for: cb.id }, [cb, b + " MHz"]);
    }));
    tune.appendChild(h("div", { class: "card cfg-card tune-card", id: "cfg-subghz" }, [
      h("div", { class: "cfg-card-head" }, [tuneHead(byKey.subghz).firstChild, rxBadge()]),
      h("div", { class: "cfg-field" }, [h("span", { class: "cfg-label", text: "Sweep bands" }), bandChecks, h("div", { class: "cfg-help", text: "Bands are checked one after another, not at the same time." })]),
      rangeField("cfg-subghz-dwell", "Band dwell time", 150, 1500, 50, cfg.subghz.dwell_ms, "ms", function (v, done) {
        state.config.subghz.dwell_ms = clampInt(v, 150, 1500, 50, DEFAULT_CONFIG.subghz.dwell_ms);
        if (done) configChanged(); else saveConfig();
      }),
      h("div", { class: "cfg-field" }, [
        h("span", { class: "cfg-label", text: "433.92 MHz consumer-traffic sensitivity" }),
        choice(Object.keys(SENS_433).map(function (k) { return [k, SENS_433[k]]; }), cfg.subghz.sensitivity_433, function (v) {
          state.config.subghz.sensitivity_433 = v; configChanged(); rerenderConfig();
        }, "433.92 MHz consumer-traffic sensitivity"),
        h("div", { class: "cfg-help", text: "How eager to be about ordinary remotes, fobs and sensors on the busy 433.92 MHz band. Repeated patterns are still labeled as patterns, not attacks." })
      ])
    ]));

    // Bluetooth
    tune.appendChild(h("div", { class: "card cfg-card tune-card", id: "cfg-ble" }, [
      h("div", { class: "cfg-card-head" }, [tuneHead(byKey.ble).firstChild, h("span", { class: "locked-inline" }, [lockIcon(), "Passive scan locked"])]),
      h("div", { class: "cfg-field" }, [
        h("span", { class: "cfg-label", text: "Sighting persistence window" }),
        choice(PERSIST, cfg.ble.persistence_min, function (v) { state.config.ble.persistence_min = Number(v); configChanged(); rerenderConfig(); }, "Sighting persistence window"),
        h("div", { class: "cfg-help", text: "How long a Bluetooth device must keep showing up before it counts as a persistent sighting." })
      ]),
      cfgRow("Track address rotation", "Links sightings that look like the same device changing its address",
        switchEl({ id: "cfg-ble-rot", on: cfg.ble.track_rotation, label: "Track address rotation", onChange: function (v) { state.config.ble.track_rotation = v; configChanged(); rerenderConfig(); } })),
      cfgRow("Ad-rate spike watch", "Notes Bluetooth devices that suddenly advertise much more often",
        switchEl({ id: "cfg-ble-adrate", on: cfg.ble.ad_rate_watch, label: "Ad-rate spike watch", onChange: function (v) { state.config.ble.ad_rate_watch = v; configChanged(); rerenderConfig(); } }))
    ]));

    // ---- Storage, retention & backup
    var resetBtn;
    if (state.resetArmed) {
      resetBtn = h("span", { class: "btn-row" }, [
        h("button", { type: "button", class: "btn btn-danger-soft", id: "cfg-reset-yes", text: "Yes, reset to defaults", on: { click: function () {
          state.config = clone(DEFAULT_CONFIG);
          state.resetArmed = false;
          configChanged("Config reset to defaults (preview)");
          renderConfig();
        } } }),
        h("button", { type: "button", class: "btn", text: "Cancel", on: { click: function () { state.resetArmed = false; renderConfig(); } } })
      ]);
    } else {
      resetBtn = h("button", { type: "button", class: "btn", id: "cfg-reset", text: "Reset Config to Defaults", on: { click: function () { state.resetArmed = true; renderConfig(); var y = $("cfg-reset-yes"); if (y) y.focus(); } } });
    }
    root.appendChild(h("div", { class: "card cfg-card", id: "cfg-storage" }, [
      h("div", { class: "cfg-card-head" }, [h("h2", { class: "card-title", text: "Storage, retention & backup" })]),
      h("div", { class: "tune-grid" }, [
        rangeField("cfg-ring", "Raw capture ring buffer limit", 512, 3072, 256, cfg.storage.ring_limit_mb, "MB", function (v, done) {
          state.config.storage.ring_limit_mb = clampInt(v, 512, 3072, 256, DEFAULT_CONFIG.storage.ring_limit_mb);
          if (done) configChanged(); else saveConfig();
        }, "When the ring buffer fills, only old raw captures roll over. The reserved incident index is never touched."),
        h("div", { class: "cfg-field" }, [
          h("span", { class: "cfg-label", text: "Retention period" }),
          choice(RETENTION.map(function (d) { return [d, d + " days"]; }), cfg.storage.retention_days, function (v) { state.config.storage.retention_days = Number(v); configChanged(); rerenderConfig(); }, "Retention period")
        ])
      ]),
      h("div", { class: "btn-row" }, [
        h("button", { type: "button", class: "btn btn-primary", id: "cfg-export", text: "Export Config JSON", on: { click: exportConfig } }),
        resetBtn
      ]),
      state.resetArmed ? h("p", { class: "small muted", text: "Reset nickname, look, alert profile, module toggles, tuning and storage settings to defaults? Local marks and notes are kept." }) : null,
      h("p", { class: "local-note", text: "Local preview: settings are stored only in this browser. Nothing is written to the device, and exported files contain settings only, never captured data." })
    ]));
  }

  function exportConfig() {
    var payload = {
      format: "krestel-config-preview",
      version: 1,
      local_preview: true,
      note: "Saved in this browser (preview). On the real hotspot this writes only safe passive settings. Receive-only locks are fixed in firmware and are not configurable.",
      exported_wall: new Date().toISOString(),
      locked_receive_only: { rx_lock: true, subghz_tx_compiled: false, ble_active_scan: false, serial_rx_disabled: true },
      config: state.config
    };
    var blob = new Blob([JSON.stringify(payload, null, 2)], { type: "application/json" });
    var url = URL.createObjectURL(blob);
    var a = h("a", { href: url, download: "krestel-config.json" });
    document.body.appendChild(a);
    a.click();
    document.body.removeChild(a);
    setTimeout(function () { URL.revokeObjectURL(url); }, 1000);
    toast("Config exported as krestel-config.json");
  }

  function goConfig(radio) {
    showView("config");
    if (radio) {
      var el = $("cfg-" + radio);
      if (el) { el.scrollIntoView({ block: "start" }); el.classList.add("cfg-focus"); }
    }
  }

  // ---------------------------------------------------------------- Radio pages
  var RADIO_SLUG = { cell: "cellular", wifi: "wifi", subghz: "subghz", ble: "ble", bluetooth: "ble", cellular: "cellular" };
  var SLUG_OF = { cellular: "cell", wifi: "wifi", subghz: "subghz", ble: "ble" };
  var RADIO_BLURB = {
    cellular: "Watches how nearby cell towers talk to the modem: identity requests, encryption, network changes and handovers.",
    wifi: "Passively listens to Wi-Fi around you, one channel at a time, and notes copycat networks and disconnect floods.",
    subghz: "Listens to remotes, fobs and sensors on 315 to 915 MHz and learns the local noise floor before flagging bursts.",
    ble: "Passively hears Bluetooth advertisements and remembers how often each device shows up. Unknown does not mean suspicious."
  };

  function sensorFor(sess, radio) {
    return (sess.sensors || []).filter(function (x) { return x.radio === radio; })[0] || {};
  }
  function radioStatus(sess, radio) {
    if (!moduleOn(radio)) return { key: "paused", label: "Paused in config" };
    var st = sensorFor(sess, radio).state || "missing";
    if (st === "ok") return { key: "ok", label: "Alive" };
    if (st === "degraded") return { key: "degraded", label: "Degraded" };
    return { key: "missing", label: cap(st) };
  }
  function statusPill(sess, radio) {
    var st = radioStatus(sess, radio);
    return h("span", { class: "status-pill st-" + st.key }, [h("span", { class: "hb-dot" }), st.label]);
  }
  function goRadio(radio) { showView("radio", { radio: radio }); }

  function mini(label, value, sub) {
    return h("div", { class: "mini" }, [
      h("div", { class: "mini-label", text: label }),
      h("div", { class: "mini-value", text: value }),
      sub ? h("div", { class: "mini-sub", text: sub }) : null
    ]);
  }

  function renderRadio() {
    var root = $("view-radio");
    clear(root);
    var sess = session();
    var radio = state.radioKey || "cellular";
    var r = RADIOS.filter(function (x) { return x.key === radio; })[0];
    var cfg = state.config;
    var paused = !moduleOn(radio);
    var sensor = sensorFor(sess, radio);
    var incs = incidentItems(sess).filter(function (it) { return it.radio === radio; });
    var raws = rawItems(sess).filter(function (it) { return it.radio === radio; });
    var topU = "green";
    incs.forEach(function (it) { if (urgRank(it.urgency) > urgRank(topU)) topU = it.urgency; });

    // Top bar: back link, switcher, actions
    root.appendChild(h("div", { class: "radio-top" }, [
      h("button", { type: "button", class: "back-link", text: "← Overview", on: { click: function () { showView("overview"); } } }),
      h("div", { class: "radio-top-row" }, [
        h("div", { class: "radio-switch", role: "group", "aria-label": "Switch radio" }, RADIOS.map(function (x) {
          return h("button", { type: "button", "aria-pressed": x.key === radio ? "true" : "false", on: { click: function () { goRadio(x.key); } } }, [radioIcon(x.key), x.name]);
        })),
        h("div", { class: "btn-row" }, [
          h("button", { type: "button", class: "btn", text: "View in Timeline", on: { click: function () { goTimeline(radio); } } }),
          h("button", { type: "button", class: "btn", text: "Tune in Config", on: { click: function () { goConfig(radio); } } })
        ])
      ])
    ]));

    // Header + health strip
    var obsCount = sensor.observations !== undefined ? sensor.observations : raws.length;
    var hero = h("div", { class: "card radio-hero u-" + topU + (paused ? " is-paused" : "") }, [
      h("div", { class: "radio-title-row" }, [
        radioIcon(radio),
        h("div", {}, [
          h("h1", { class: "radio-title", id: "radio-title", text: r.name }),
          h("div", { class: "radio-sensor mono", text: r.sensor })
        ]),
        statusPill(sess, radio)
      ]),
      h("p", { class: "hero-text", text: RADIO_BLURB[radio] }),
      paused ? h("div", { class: "paused-note", text: r.name + " monitoring is paused in Config. Nothing new is being listened for, and every earlier observation is kept below." }) : null,
      h("div", { class: "mini-grid" }, [
        mini("Monitoring", paused ? "Paused in config" : "Listening", paused ? "Turned off in Config" : "Passive, receive-only"),
        mini("Uptime", fmtUptime(sensor.uptime_ms || 0), "This session"),
        mini("Last heartbeat", sensor.last_heartbeat_s_ago !== undefined ? sensor.last_heartbeat_s_ago + " s ago" : "n/a", "Before session end"),
        mini("Observations", String(obsCount), raws.length + " raw in timeline"),
        mini("Dropped events", String(sensor.dropped_count !== undefined ? sensor.dropped_count : 0), "Ring buffer / queue"),
        mini("Incidents", String(incs.length), incs.length ? "Highest urgency: " + cap(topU) : "None grouped")
      ]),
      sensor.note ? h("p", { class: "small muted", text: "Sensor note: " + sensor.note }) : null
    ]);
    root.appendChild(hero);

    var cols = h("div", { class: "radio-cols" });
    root.appendChild(cols);
    if (radio === "cellular") cellSnapshot(sess, cols);
    else if (radio === "wifi") wifiSnapshot(sess, cols);
    else if (radio === "subghz") subghzSnapshot(sess, cols);
    else bleSnapshot(sess, cols);

    // Recent sightings & alerts
    root.appendChild(h("div", { class: "section-head" }, [
      h("h2", { class: "section-title", text: "Recent sightings & alerts" }),
      h("span", { class: "section-sub", text: "Tap any row to inspect it" })
    ]));
    var list = h("div", { class: "incident-list" });
    var items = incs.slice().sort(function (a, b) { return urgRank(b.urgency) - urgRank(a.urgency) || b.host_ms - a.host_ms; });
    if (!items.length) list.appendChild(h("p", { class: "card empty", text: "No grouped incidents for " + r.name + " in this session." }));
    items.forEach(function (it) { list.appendChild(incidentRow(it)); });
    root.appendChild(list);
    if (raws.length) {
      root.appendChild(h("div", { class: "section-head" }, [
        h("h2", { class: "section-title", text: "All " + r.name + " observations" }),
        h("span", { class: "section-sub", text: raws.length + " raw, newest first" })
      ]));
      var rl = h("div", { class: "incident-list" });
      raws.slice().sort(function (a, b) { return b.host_ms - a.host_ms; }).forEach(function (it) { rl.appendChild(incidentRow(it)); });
      root.appendChild(rl);
    }
  }

  function exampleTag() { return h("span", { class: "mini-example", text: "Example data" }); }

  function snapCard(title, tag, children) {
    return h("div", { class: "card cfg-card" }, [
      h("div", { class: "cfg-card-head" }, [h("h2", { class: "card-title", text: title }), tag || null])
    ].concat(children));
  }

  function obsRow(sess, e, i, main, sub) {
    var key = sess.session.session_id + "/obs-" + i;
    return h("li", {}, [
      h("span", { class: "snap-time", text: fmtTime(wallFor(sess, e)) }),
      h("button", { type: "button", class: "ssid-btn", on: { click: function (ev) { openDrawer(key, ev.currentTarget); } } }, [
        h("span", { class: "snap-main" }, [h("span", { class: "ssid-name", text: main }), sub ? h("span", { class: "small muted", text: sub }) : null]),
        pills(e.classification.urgency, e.confidence, true)
      ])
    ]);
  }
  function indexedEvents(sess, pred) {
    var out = [];
    sess.events.forEach(function (e, i) { if (pred(e)) out.push([e, i]); });
    return out;
  }

  function cellSnapshot(sess, cols) {
    var cfg = state.config;
    var evs = indexedEvents(sess, function (e) { return radioOf(e) === "cellular"; });
    var transitions = evs.filter(function (x) { var t = x[0].classification.event_type; return t === "cell_serving_cell" || t === "cell_serving_cell_change" || t === "cell_tac_change"; });
    var rats = {};
    evs.forEach(function (x) { var rat = x[0].radio_context && x[0].radio_context.rat; if (rat) rats[rat] = true; });
    var legacy = evs.filter(function (x) { var rat = (x[0].radio_context && x[0].radio_context.rat) || ""; return /GSM|2G|UMTS|3G|WCDMA/i.test(rat); }).length;
    var lastServing = null;
    var lastServingTac = null;
    evs.forEach(function (x) {
      var m = x[0].measurements;
      if (!m || !m.serving_cell_id) return;
      // A different serving cell starts a fresh TAC lookup; later observations on the
      // same cell (e.g. a release) may omit the TAC, so keep the last one recorded for it.
      if (!lastServing || lastServing.serving_cell_id !== m.serving_cell_id) lastServingTac = null;
      lastServing = m;
      if (typeof m.tac === "number" || (typeof m.tac === "string" && m.tac !== "")) lastServingTac = m.tac;
    });
    var lastServingTacText = !lastServing ? "" : (lastServingTac !== null ? "TAC " + lastServingTac : "TAC not recorded");
    var lastRat = evs.length ? (evs[evs.length - 1][0].radio_context || {}).rat : null;

    cols.appendChild(snapCard("Cell snapshot", null, [
      h("div", { class: "kv-inline" }, [
        mini("Primary network", "LTE", moduleOn("cellular") ? "Always on while Cell enabled" : "Paused in config"),
        mini("Last seen network", lastRat || "n/a", "Networks seen: " + (Object.keys(rats).join(", ") || "n/a")),
        mini("2G/3G watch", cfg.cell.watch_2g3g ? "On" : "Off in Config", legacy + " older-network observations"),
        mini("Early warnings", cfg.cell.single_indicator_warnings ? "Single clue is enough" : "Waits for more clues", "Set in Config"),
        mini("Last serving cell", lastServing ? String(lastServing.serving_cell_id) : "n/a", lastServingTacText),
        mini("Tower / TAC changes", String(transitions.filter(function (x) { return x[0].classification.event_type !== "cell_serving_cell"; }).length), "Recorded for context")
      ]),
      h("h3", { class: "cfg-label", text: "Serving-cell and tracking-area changes" }),
      transitions.length ? h("ul", { class: "snap-list" }, transitions.map(function (x) {
        var e = x[0], m = e.measurements || {};
        var t = e.classification.event_type;
        var main = t === "cell_tac_change" ? "TAC " + m.previous_tac + " → " + m.tac : (t === "cell_serving_cell_change" ? "Cell " + m.previous_serving_cell_id + " → " + m.serving_cell_id : "Attached to cell " + m.serving_cell_id);
        return obsRow(sess, e, x[1], main, headline(t, e.confidence) + (m.rsrp_dbm !== undefined ? " · " + m.rsrp_dbm + " dBm" : ""));
      })) : h("p", { class: "small muted", text: "No serving-cell changes recorded in this session." })
    ]));

    var pts = [];
    evs.forEach(function (x) {
      var m = x[0].measurements || {};
      if (typeof m.rsrp_dbm === "number") pts.push([hostMs(sess, x[0]) / 60000, m.rsrp_dbm]);
    });
    cols.appendChild(snapCard("Signal trend", exampleTag(), [
      pts.length ? sparkline(pts, "dBm") : h("p", { class: "small muted", text: "No signal measurements in this session." }),
      h("p", { class: "small muted", text: "Serving-cell signal strength (RSRP) at each recorded cell observation, in minutes since the session started. Sample data for preview." })
    ]));
  }

  function sparkline(pts, unit) {
    var W = 520, H = 190, padL = 44, padR = 12, padT = 14, padB = 30;
    var xs = pts.map(function (p) { return p[0]; }), ys = pts.map(function (p) { return p[1]; });
    var xmin = Math.min.apply(null, xs), xmax = Math.max.apply(null, xs);
    var ymin = Math.floor((Math.min.apply(null, ys) - 3) / 5) * 5, ymax = Math.ceil((Math.max.apply(null, ys) + 3) / 5) * 5;
    if (xmax === xmin) xmax = xmin + 1;
    var pw = W - padL - padR, ph = H - padT - padB;
    function X(v) { return padL + (v - xmin) / (xmax - xmin) * pw; }
    function Y(v) { return padT + ph - (v - ymin) / (ymax - ymin) * ph; }
    var svg = s("svg", { class: "spark", viewBox: "0 0 " + W + " " + H, role: "img", "aria-label": "Signal trend in " + unit });
    for (var g = 0; g <= 3; g++) {
      var v = ymin + (ymax - ymin) * g / 3;
      svg.appendChild(s("line", { class: "grid", x1: padL, x2: W - padR, y1: Y(v), y2: Y(v), stroke: "var(--chart-grid)" }));
      svg.appendChild(s("text", { x: padL - 6, y: Y(v) + 4, "text-anchor": "end", text: Math.round(v) }));
    }
    var d = pts.map(function (p, i) { return (i ? "L" : "M") + X(p[0]).toFixed(1) + " " + Y(p[1]).toFixed(1); }).join(" ");
    svg.appendChild(s("path", { class: "spark-area", d: d + " L" + X(pts[pts.length - 1][0]).toFixed(1) + " " + (padT + ph) + " L" + X(pts[0][0]).toFixed(1) + " " + (padT + ph) + " Z" }));
    svg.appendChild(s("path", { class: "spark-line", d: d }));
    pts.forEach(function (p) { svg.appendChild(s("circle", { class: "spark-dot", cx: X(p[0]).toFixed(1), cy: Y(p[1]).toFixed(1), r: 2.6 })); });
    [xmin, (xmin + xmax) / 2, xmax].forEach(function (v, i) {
      svg.appendChild(s("text", { x: X(v), y: H - 10, "text-anchor": i === 0 ? "start" : i === 2 ? "end" : "middle", text: Math.round(v) + " min" }));
    });
    return svg;
  }

  function wifiSnapshot(sess, cols) {
    var cfg = state.config;
    var cov = (sess.coverage && sess.coverage.wifi) || { channels: [] };
    cols.appendChild(snapCard("Wi-Fi snapshot", null, [
      h("div", { class: "kv-inline" }, [
        mini("Channel profile", WIFI_PROFILES[cfg.wifi.profile], "Recorded session: " + (cov.profile || "n/a")),
        mini("Channel dwell", cfg.wifi.dwell_ms + " ms", "Per channel visit (Config)"),
        mini("Channel switches", (cov.switch_gaps || 0).toLocaleString(), "Avg gap " + (cov.switch_gap_ms_avg || 0) + " ms"),
        mini("Not listening", "about " + fmtSecs(cov.gap_total_s || 0), "Total channel-switch gaps")
      ]),
      h("div", { class: "chart-wrap" }, wifiChart(cov.channels)),
      h("div", { class: "legend" }, [
        h("span", {}, [h("i", { class: "swatch sw-bar" }), "Time observed on channel"]),
        h("span", {}, [h("i", { class: "swatch sw-gap" }), "Not monitored"])
      ]),
      h("p", { class: "note", text: "One Wi-Fi radio listens to one channel at a time and hops between them in turn. These bars are time spent on each channel, not simultaneous coverage." })
    ]));

    // Top SSIDs: grouped by SSID, worst urgency first. Names are untrusted and inserted as text only.
    var bySsid = {};
    indexedEvents(sess, function (e) { return radioOf(e) === "wifi" && e.measurements && typeof e.measurements.ssid === "string"; }).forEach(function (x) {
      var e = x[0], m = e.measurements;
      var k = m.ssid;
      if (!bySsid[k]) bySsid[k] = { ssid: k, bssids: {}, count: 0, worst: null, security: {} };
      var g = bySsid[k];
      g.count++;
      if (m.bssid) g.bssids[m.bssid] = true;
      if (m.security) g.security[m.security] = true;
      var score = urgRank(e.classification.urgency) * 10 + confRank(e.confidence);
      if (!g.worst || score > g.worst.score) g.worst = { score: score, e: e, i: x[1] };
    });
    var groups = Object.keys(bySsid).map(function (k) { return bySsid[k]; }).sort(function (a, b) { return b.worst.score - a.worst.score || b.count - a.count; });
    cols.appendChild(snapCard("Top seen networks & oddities", null, [
      groups.length ? h("ul", { class: "snap-list" }, groups.map(function (g) {
        var nb = Object.keys(g.bssids).length;
        return obsRow(sess, g.worst.e, g.worst.i, g.ssid === "" ? "(hidden name)" : g.ssid,
          nb + (nb === 1 ? " radio ID" : " radio IDs") + " · " + Object.keys(g.security).join(", ") + " · " + g.count + (g.count === 1 ? " observation" : " observations"));
      })) : h("p", { class: "small muted", text: "No named Wi-Fi networks recorded in this session." }),
      h("p", { class: "small muted", text: "Network names are shown exactly as broadcast, as plain text." })
    ]));
  }

  function subghzSnapshot(sess, cols) {
    var cfg = state.config;
    var sg = (sess.coverage && sess.coverage.subghz) || { frequencies: [], gaps: [] };
    var enabled = BANDS.filter(function (b) { return cfg.subghz.bands[b]; });
    cols.appendChild(snapCard("Sub-GHz snapshot", rxBadge(), [
      h("div", { class: "band-chips" }, BANDS.map(function (b) {
        return h("span", { class: "band-chip" + (cfg.subghz.bands[b] ? "" : " is-off"), text: b + " MHz" });
      })),
      h("div", { class: "kv-inline" }, [
        mini("Active sweep bands", enabled.length + " of 4", enabled.join(" / ") + " MHz"),
        mini("Band dwell", cfg.subghz.dwell_ms + " ms", "Set in Config"),
        mini("433.92 MHz sensitivity", SENS_433[cfg.subghz.sensitivity_433], "Consumer-traffic band"),
        mini("Sweep cycles", (sg.sweep_cycles || 0).toLocaleString(), "Recorded session")
      ]),
      sweepStrip(sg),
      h("div", { class: "legend" }, [
        h("span", {}, [h("i", { class: "swatch sw-bar" }), "Share of session spent listening"]),
        h("span", {}, [h("i", { class: "swatch sw-occ" }), "Frequency occupancy (thin orange line)"])
      ]),
      h("div", { class: "table-wrap" }, h("table", {}, [
        h("thead", {}, h("tr", {}, [h("th", { text: "Band" }), h("th", { class: "num", text: "Noise floor" }), h("th", { class: "num", text: "Bursts" }), h("th", { class: "num", text: "Occupancy" })])),
        h("tbody", {}, (sg.frequencies || []).map(function (f) {
          return h("tr", {}, [
            h("td", { text: f.frequency_mhz + " MHz" }),
            h("td", { class: "num", text: f.noise_floor_dbm + " dBm" }),
            h("td", { class: "num", text: String(f.bursts) }),
            h("td", { class: "num", text: f.occupancy_pct + "%" })
          ]);
        }))
      ])),
      h("p", { class: "note", text: "The CC1101 checks 315 → 433.92 → 868 → 915 MHz one after another. A sweep is sequential observation, not simultaneous reception, and it only ever receives." })
    ]));
    var raws = rawItems(sess).filter(function (it) { return it.radio === "subghz"; });
    cols.appendChild(snapCard("Burst notes", null, [
      raws.length ? h("ul", { class: "snap-list" }, raws.map(function (it) {
        var e = it.event, m = e.measurements || {};
        var f = e.radio_context && e.radio_context.frequency_mhz;
        return obsRow(sess, e, it.index, it.title, (f ? f + " MHz · " : "") + (m.elevation_db !== undefined ? m.elevation_db + " dB above noise floor" : (e.classification.reasons || [])[0] || ""));
      })) : h("p", { class: "small muted", text: "No Sub-GHz bursts recorded in this session." }),
      h("p", { class: "small muted", text: "Repeated bursts are labeled as repeated patterns. Repetition alone does not prove a replay attack." })
    ]));
  }

  function bleSnapshot(sess, cols) {
    var cfg = state.config;
    var evs = indexedEvents(sess, function (e) { return radioOf(e) === "ble"; });
    var addrs = {}, names = {};
    var persistent = {}, rotation = 0, spikes = 0, companies = {};
    evs.forEach(function (x) {
      var e = x[0], m = e.measurements || {}, t = e.classification.event_type;
      if (m.address) { addrs[m.address] = true; if (m.name) names[m.address] = m.name; }
      if (t === "ble_persistent_sighting" && m.address) persistent[m.address] = Math.max(persistent[m.address] || 0, m.sightings || 0);
      if (t === "ble_addr_rotation_pattern") rotation++;
      if (t === "ble_ad_rate_spike") spikes++;
      if (m.company_id !== undefined) {
        var c = String(m.company_id);
        if (!companies[c]) companies[c] = { count: 0, addrs: {} };
        companies[c].count++;
        if (m.address) companies[c].addrs[m.address] = true;
      }
    });
    var COMPANY = { "6": "Microsoft", "76": "Apple", "117": "Samsung" };
    cols.appendChild(snapCard("Bluetooth snapshot", h("span", { class: "locked-inline" }, [lockIcon(), "Passive scan locked"]), [
      h("div", { class: "kv-inline" }, [
        mini("Scan mode", moduleOn("ble") ? "Passive listening" : "Paused in config", "Never sends scan requests"),
        mini("Tracked advertisers", String(Object.keys(addrs).length), evs.length + " Bluetooth observations"),
        mini("Persistent sightings", String(Object.keys(persistent).length), "Window: " + (PERSIST.filter(function (p) { return p[0] === cfg.ble.persistence_min; })[0] || [0, ""])[1]),
        mini("Address rotations", cfg.ble.track_rotation ? String(rotation) : "Tracking off", cfg.ble.track_rotation ? "Patterns noted" : "Set in Config"),
        mini("Ad-rate spikes", cfg.ble.ad_rate_watch ? String(spikes) : "Watch off", cfg.ble.ad_rate_watch ? "Noted for review" : "Set in Config"),
        mini("Named devices", String(Object.keys(names).length), "Broadcast a name")
      ]),
      h("p", { class: "small muted", text: "An unfamiliar Bluetooth device is an observation, not proof of tracking." })
    ]));

    var comp = Object.keys(companies).sort(function (a, b) { return companies[b].count - companies[a].count; });
    var devList = Object.keys(addrs);
    cols.appendChild(snapCard("Manufacturers & devices", null, [
      comp.length ? h("div", { class: "table-wrap" }, h("table", {}, [
        h("thead", {}, h("tr", {}, [h("th", { text: "Company ID" }), h("th", { text: "Maker" }), h("th", { class: "num", text: "Devices" }), h("th", { class: "num", text: "Observations" })])),
        h("tbody", {}, comp.map(function (c) {
          return h("tr", {}, [
            h("td", { class: "mono", text: c }),
            h("td", { text: COMPANY[c] || "Unknown maker" }),
            h("td", { class: "num", text: String(Object.keys(companies[c].addrs).length) }),
            h("td", { class: "num", text: String(companies[c].count) })
          ]);
        }))
      ])) : h("p", { class: "small muted", text: "No manufacturer data recorded in this session." }),
      devList.length ? h("ul", { class: "snap-list" }, devList.map(function (a) {
        var last = null, li = -1;
        evs.forEach(function (x) { if (x[0].measurements && x[0].measurements.address === a) { last = x[0]; li = x[1]; } });
        return obsRow(sess, last, li, names[a] ? "“" + names[a] + "” · " + a : a, (last.measurements.sightings !== undefined ? last.measurements.sightings + " sightings · " : "") + (last.measurements.rssi_dbm !== undefined ? last.measurements.rssi_dbm + " dBm" : ""));
      })) : null
    ]));
  }

  // ---------------------------------------------------------------- Theme / toast
  function currentTheme() { return document.documentElement.getAttribute("data-theme") === "light" ? "light" : "dark"; }
  function setTheme(theme) {
    document.documentElement.setAttribute("data-theme", theme);
    $("theme-toggle").setAttribute("aria-label", theme === "dark" ? "Switch to light theme" : "Switch to dark theme");
    try { localStorage.setItem(THEME_KEY, theme); } catch (e) { /* ignore */ }
    if (state.view === "system") renderSystem();
  }
  function toggleTheme() { setTheme(currentTheme() === "dark" ? "light" : "dark"); }

  var toastTimer = null;
  function toast(msg) {
    var t = $("toast");
    t.textContent = msg;
    t.hidden = false;
    if (toastTimer) clearTimeout(toastTimer);
    toastTimer = setTimeout(function () { t.hidden = true; }, 1600);
  }

  // ---------------------------------------------------------------- Map (offline SVG route map)
  // Pure inline SVG: no map tiles, no network requests. Works fully offline.
  var PINS_KEY = "krestel.pins.preview.v1";
  var PIN_LABEL_MAX = 60;
  var LOCATION_MODES = [["off", "Off"], ["labels", "Manual labels only"], ["coordinates", "Optional coordinates"]];
  var LOCATION_MODE_HELP = {
    off: "Off: locations are hidden on the Map. Recorded data is not changed.",
    labels: "Manual labels only: stops are shown by name in travel order on a simple stop strip. Coordinates are not drawn.",
    coordinates: "Optional coordinates: stops that have coordinates are placed on a relative offline map. Stops with only a label are listed beside it."
  };

  state.map = { radio: "all", urgency: "all", showRoute: true, highlightTrail: true, trail: null };
  state.pins = loadPins();
  state.pinDraft = { label: "", stop: "", labelOnly: false };
  state.clearPinsArmed = false;

  function loadPins() {
    try {
      var raw = localStorage.getItem(PINS_KEY);
      var arr = raw ? JSON.parse(raw) : [];
      if (!Array.isArray(arr)) return [];
      return arr.filter(function (p) { return p && typeof p === "object" && typeof p.label === "string" && typeof p.session_id === "string"; })
        .slice(0, 200)
        .map(function (p, i) {
          return {
            id: typeof p.id === "string" ? p.id : "pin-" + i,
            session_id: p.session_id,
            label: cleanPinLabel(p.label),
            stop_label: typeof p.stop_label === "string" ? p.stop_label.slice(0, 80) : "",
            lat: finiteOrNull(p.lat),
            lon: finiteOrNull(p.lon),
            created_wall: typeof p.created_wall === "string" ? p.created_wall : null
          };
        });
    } catch (e) { return []; }
  }
  function savePins() {
    try { localStorage.setItem(PINS_KEY, JSON.stringify(state.pins)); } catch (e) { /* ignore */ }
  }
  function finiteOrNull(v) { return typeof v === "number" && isFinite(v) ? v : null; }
  function cleanPinLabel(v) {
    if (typeof v !== "string") return "";
    return v.replace(/[\u0000-\u001f\u007f]/g, "").slice(0, PIN_LABEL_MAX);
  }
  function locationMode() { return state.config && state.config.location ? state.config.location.mode : "coordinates"; }

  function routeStops(sess) {
    var stops = sess.route && Array.isArray(sess.route.stops) ? sess.route.stops : [];
    return stops.map(function (st, i) {
      return {
        index: i,
        id: String(st.id || "stop-" + i),
        label: typeof st.label === "string" ? st.label : "Stop " + (i + 1),
        lat: finiteOrNull(st.lat),
        lon: finiteOrNull(st.lon),
        arrive_ms: typeof st.arrive_ms === "number" ? st.arrive_ms : null,
        depart_ms: typeof st.depart_ms === "number" ? st.depart_ms : null
      };
    });
  }
  function stopByLabel(stops, label) {
    for (var i = 0; i < stops.length; i++) if (stops[i].label === label) return stops[i];
    return null;
  }
  function stopAtTime(stops, ms) {
    for (var i = 0; i < stops.length; i++) {
      var a = stops[i].arrive_ms, b = stops[i].depart_ms;
      if (a !== null && b !== null && ms >= a && ms < b) return stops[i];
    }
    return null;
  }
  // Location of an item: explicit event/bookmark location first, otherwise the route stop at that time.
  function itemLocation(sess, it) {
    var stops = routeStops(sess);
    var loc = null;
    if (it.kind === "bookmark") {
      var bm = (sess.bookmarks || [])[Number(String(it.key).split("/bm-")[1])];
      if (bm && bm.location) loc = bm.location;
    } else {
      (it.indexes || []).some(function (i) {
        var e = sess.events[i];
        if (e && e.location && typeof e.location === "object") { loc = e.location; return true; }
        return false;
      });
    }
    var label = loc && typeof loc.label === "string" ? loc.label : null;
    var stop = label ? stopByLabel(stops, label) : stopAtTime(stops, it.host_ms);
    if (!label && stop) label = stop.label;
    var lat = loc ? finiteOrNull(loc.lat) : (stop ? stop.lat : null);
    var lon = loc ? finiteOrNull(loc.lon) : (stop ? stop.lon : null);
    if (!label && !stop) return null;
    return { label: label || "Unknown stop", stopIndex: stop ? stop.index : -1, lat: lat, lon: lon, source: loc && loc.source ? String(loc.source) : null };
  }

  function haversineKm(a, b) {
    if (a.lat === null || a.lon === null || b.lat === null || b.lon === null) return null;
    var R = 6371.0088, rad = Math.PI / 180;
    var dLat = (b.lat - a.lat) * rad, dLon = (b.lon - a.lon) * rad;
    var s = Math.sin(dLat / 2) * Math.sin(dLat / 2) + Math.cos(a.lat * rad) * Math.cos(b.lat * rad) * Math.sin(dLon / 2) * Math.sin(dLon / 2);
    return 2 * R * Math.asin(Math.min(1, Math.sqrt(s)));
  }
  function fmtKm(km) {
    if (km === null) return "distance unavailable (label-only stops)";
    var mi = km * 0.621371;
    if (km < 1) return Math.round(km * 1000) + " m (" + mi.toFixed(2) + " mi)";
    return km.toFixed(1) + " km (" + mi.toFixed(1) + " mi)";
  }

  // Map pins: grouped incidents, bookmarks, and notable raw observations not already in an incident.
  function mapPins(sess) {
    var inIncident = {};
    incidentItems(sess).forEach(function (it) { it.indexes.forEach(function (i) { inIncident[i] = true; }); });
    var pins = incidentItems(sess).map(function (it) { return { item: it, loc: itemLocation(sess, it) }; });
    rawItems(sess).forEach(function (it) {
      if (inIncident[it.index] || urgRank(it.urgency) < 1) return;
      pins.push({ item: it, loc: itemLocation(sess, it) });
    });
    bookmarkItems(sess).forEach(function (it) { pins.push({ item: it, loc: itemLocation(sess, it), bookmark: true }); });
    var sid = sess.session.session_id;
    state.pins.forEach(function (p) {
      if (p.session_id !== sid) return;
      var stops = routeStops(sess);
      var stop = stopByLabel(stops, p.stop_label);
      pins.push({
        manual: p,
        item: { key: sid + "/pin-" + p.id, kind: "manual_pin", radio: "system", urgency: "green", confidence: null, title: "Manual pin", label: p.label, host_ms: 0 },
        loc: { label: p.stop_label || "Manual pin", stopIndex: stop ? stop.index : -1, lat: p.lat, lon: p.lon, source: "manual" }
      });
    });
    return pins.filter(function (p) { return p.loc; });
  }

  function identityOf(e) {
    var m = e.measurements || {};
    var r = radioOf(e);
    if (r === "ble" && typeof m.address === "string") return { radio: r, id: "ble:" + m.address, label: (m.name ? m.name + " · " : "") + m.address };
    if (r === "wifi" && typeof m.ssid === "string" && m.ssid !== "") return { radio: r, id: "wifi:" + m.ssid, label: "“" + m.ssid + "”" };
    if (r === "cellular" && m.serving_cell_id !== undefined && m.serving_cell_id !== null) return { radio: r, id: "cell:" + m.serving_cell_id, label: "Cell " + m.serving_cell_id };
    return null;
  }

  // Computed from session data: identities observed at 2+ distinct stops.
  function repeatSightings(sess) {
    var groups = {};
    var raws = rawItems(sess);
    raws.forEach(function (it) {
      var e = it.event;
      var idn = identityOf(e);
      if (!idn) return;
      var loc = itemLocation(sess, it);
      if (!loc) return;
      var g = groups[idn.id] || (groups[idn.id] = { key: idn.id, radio: idn.radio, label: idn.label, sightings: [], worst: "green", worstConf: "low" });
      g.sightings.push({ host_ms: it.host_ms, loc: loc, index: it.index, key: it.key, urgency: it.urgency });
      if (urgRank(it.urgency) > urgRank(g.worst)) { g.worst = it.urgency; g.worstConf = it.confidence; }
    });
    // Prefer the grouped incident for the same identity when opening details.
    var incs = incidentItems(sess);
    return Object.keys(groups).map(function (k) { return groups[k]; }).map(function (g) {
      g.sightings.sort(function (a, b) { return a.host_ms - b.host_ms; });
      var order = [], seen = {};
      g.sightings.forEach(function (x) {
        if (!seen[x.loc.label]) { seen[x.loc.label] = { label: x.loc.label, lat: x.loc.lat, lon: x.loc.lon, stopIndex: x.loc.stopIndex, first_ms: x.host_ms, count: 0 }; order.push(seen[x.loc.label]); }
        seen[x.loc.label].count++;
      });
      g.stops = order;
      g.first_ms = g.sightings[0].host_ms;
      g.last_ms = g.sightings[g.sightings.length - 1].host_ms;
      var located = order.filter(function (s) { return s.lat !== null && s.lon !== null; });
      g.distance_km = located.length >= 2 ? haversineKm(located[0], located[located.length - 1]) : null;
      g.detailKey = null;
      for (var i = 0; i < incs.length && !g.detailKey; i++) {
        var hit = incs[i].indexes.some(function (ix) { var e = sess.events[ix]; var idn = e && identityOf(e); return idn && idn.id === g.key; });
        if (hit) g.detailKey = incs[i].key;
      }
      if (!g.detailKey) g.detailKey = g.sightings[0].key;
      return g;
    }).filter(function (g) { return g.stops.length >= 2; })
      .sort(function (a, b) { return b.stops.length - a.stops.length || a.first_ms - b.first_ms; });
  }

  function svgEl(tag, props, text) {
    var n = s(tag, props);
    if (text !== undefined && text !== null) n.textContent = String(text);
    return n;
  }
  function clickable(node, fn) {
    node.addEventListener("click", fn);
    node.addEventListener("keydown", function (ev) { if (ev.key === "Enter" || ev.key === " ") { ev.preventDefault(); fn(ev); } });
  }

  // Layout: returns { project(stop) -> {x,y} | null, width, height, mode }
  function mapLayout(stops, mode) {
    var W = 760, H = 470;
    var located = stops.filter(function (st) { return st.lat !== null && st.lon !== null; });
    if (mode === "coordinates" && located.length >= 1) {
      var lat0 = located.reduce(function (a, st) { return a + st.lat; }, 0) / located.length;
      var kx = Math.cos(lat0 * Math.PI / 180);
      var xs = located.map(function (st) { return st.lon * kx; }), ys = located.map(function (st) { return st.lat; });
      var minX = Math.min.apply(null, xs), maxX = Math.max.apply(null, xs);
      var minY = Math.min.apply(null, ys), maxY = Math.max.apply(null, ys);
      var padX = 120, padTop = 70, padBottom = 70;
      var spanX = Math.max(maxX - minX, 1e-6), spanY = Math.max(maxY - minY, 1e-6);
      var scale = Math.min((W - padX * 2) / spanX, (H - padTop - padBottom) / spanY);
      if (!isFinite(scale) || located.length === 1) scale = 1;
      var offX = (W - spanX * scale) / 2, offY = (H - spanY * scale) / 2;
      return {
        W: W, H: H, geo: true,
        at: function (st) {
          if (!st || st.lat === null || st.lon === null) return null;
          return { x: offX + (st.lon * kx - minX) * scale, y: H - (offY + (st.lat - minY) * scale) };
        }
      };
    }
    // Label strip: stops evenly spaced in travel order along a gentle path.
    var n = Math.max(stops.length, 1);
    return {
      W: W, H: 300, geo: false,
      at: function (st) {
        if (!st) return null;
        var x = n === 1 ? W / 2 : 80 + st.index * (W - 160) / (n - 1);
        var y = 150 + (st.index % 2 === 0 ? -28 : 28);
        return { x: x, y: y };
      }
    };
  }

  function renderMapSvg(sess, stops, pins, repeats) {
    var mode = locationMode();
    var layout = mapLayout(stops, mode);
    var W = layout.W, H = layout.H;
    var svg = s("svg", { class: "map-svg", viewBox: "0 0 " + W + " " + H, role: "group", "aria-label": "Offline route map" });
    svg.appendChild(s("rect", { class: "map-bg", x: 0, y: 0, width: W, height: H, rx: 14 }));
    // Topographic-style dot grid, drawn locally.
    var dots = s("g", { class: "map-dots", "aria-hidden": "true" });
    for (var gx = 16; gx < W; gx += 22) for (var gy = 16; gy < H; gy += 22) dots.appendChild(s("circle", { cx: gx, cy: gy, r: 1.1 }));
    svg.appendChild(dots);
    if (layout.geo) {
      var rings = s("g", { class: "map-contours", "aria-hidden": "true" });
      [[150, 120, 90, 50], [150, 120, 62, 32], [610, 360, 110, 60], [610, 360, 76, 38]].forEach(function (c) {
        rings.appendChild(s("ellipse", { cx: c[0], cy: c[1], rx: c[2], ry: c[3] }));
      });
      svg.appendChild(rings);
    }

    var stopPts = stops.map(function (st) { return { st: st, p: layout.at(st) }; });

    // Route line through stops in time order. Label-only stops are skipped on the coordinate map.
    if (state.map.showRoute) {
      var placed = stopPts.filter(function (x) { return x.p; });
      for (var i = 1; i < placed.length; i++) {
        var gap = placed[i].st.index - placed[i - 1].st.index > 1;
        svg.appendChild(s("line", {
          class: "map-route" + (gap ? " map-route-gap" : ""),
          x1: placed[i - 1].p.x.toFixed(1), y1: placed[i - 1].p.y.toFixed(1),
          x2: placed[i].p.x.toFixed(1), y2: placed[i].p.y.toFixed(1)
        }));
      }
    }

    // Highlighted repeat trail.
    var trail = state.map.highlightTrail && state.map.trail ? repeats.filter(function (g) { return g.key === state.map.trail; })[0] : null;
    if (trail) {
      var tp = trail.stops.map(function (st) {
        var stop = st.stopIndex >= 0 ? stops[st.stopIndex] : null;
        var p = stop ? layout.at(stop) : (layout.geo ? null : null);
        if (!p && layout.geo && st.lat !== null && st.lon !== null) p = layout.at({ lat: st.lat, lon: st.lon });
        return p;
      }).filter(Boolean);
      if (tp.length >= 2) {
        svg.appendChild(s("polyline", { class: "map-trail-glow", points: tp.map(function (p) { return p.x.toFixed(1) + "," + p.y.toFixed(1); }).join(" ") }));
        svg.appendChild(s("polyline", { class: "map-trail", points: tp.map(function (p) { return p.x.toFixed(1) + "," + p.y.toFixed(1); }).join(" ") }));
      }
      tp.forEach(function (p) { svg.appendChild(s("circle", { class: "map-trail-ring", cx: p.x.toFixed(1), cy: p.y.toFixed(1), r: 20 })); });
    }

    // Pins first (so stop labels can avoid them), fanned in an arc around each stop.
    var f = state.map;
    var visible = pins.filter(function (p) {
      if (p.manual) return true;
      if (f.radio !== "all" && p.item.radio !== f.radio) return false;
      if (f.urgency !== "all" && p.item.urgency !== f.urgency) return false;
      return true;
    });
    var byStop = {};
    var unplaced = [];
    visible.forEach(function (p) {
      var stop = p.loc.stopIndex >= 0 ? stops[p.loc.stopIndex] : null;
      var base = stop ? layout.at(stop) : null;
      if (!base && layout.geo && p.loc.lat !== null && p.loc.lon !== null) base = layout.at({ lat: p.loc.lat, lon: p.loc.lon });
      if (!base) { unplaced.push(p); return; }
      var k = stop ? "s" + stop.index : "x" + p.loc.label;
      (byStop[k] = byStop[k] || { base: base, list: [] }).list.push(p);
    });
    var placedStops = stopPts.filter(function (x) { return x.p; });
    var obstacles = []; // boxes that labels should avoid
    placedStops.forEach(function (x) { obstacles.push({ x1: x.p.x - 10, y1: x.p.y - 10, x2: x.p.x + 10, y2: x.p.y + 10 }); });
    var pinLayer = s("g", { class: "map-pin-layer" });
    Object.keys(byStop).forEach(function (k) {
      var grp = byStop[k];
      var n = grp.list.length;
      grp.list.sort(function (a, b) { return urgRank(b.item.urgency) - urgRank(a.item.urgency) || a.item.host_ms - b.item.host_ms; });
      // Arc faces away from the nearest other stop, so clusters stay readable.
      var away = Math.PI / 2;
      var best = null, bd = Infinity;
      placedStops.forEach(function (x) {
        var dx = x.p.x - grp.base.x, dy = x.p.y - grp.base.y, d = Math.sqrt(dx * dx + dy * dy);
        if (d > 1 && d < bd) { bd = d; best = { dx: dx, dy: dy }; }
      });
      if (best && bd < 170) away = Math.atan2(-best.dy, -best.dx);
      var radius = 27;
      var spread = Math.min(0.62, 2.4 / Math.max(n, 1));
      grp.list.forEach(function (p, i) {
        var ang = away + (i - (n - 1) / 2) * spread;
        var px = Math.max(12, Math.min(W - 12, grp.base.x + Math.cos(ang) * radius));
        var py = Math.max(12, Math.min(H - 12, grp.base.y + Math.sin(ang) * radius));
        obstacles.push({ x1: px - 10, y1: py - 10, x2: px + 10, y2: py + 10 });
        var cls = "map-pin u-" + p.item.urgency + (p.manual ? " map-pin-manual" : "") + (p.bookmark ? " map-pin-bookmark" : "");
        var g = s("g", { class: cls, tabindex: "0", role: "button" });
        var name = (p.manual ? "Manual pin: " + p.manual.label : p.bookmark ? "Field bookmark: " + p.item.label : p.item.title) + " at " + p.loc.label;
        g.appendChild(svgEl("title", {}, name));
        g.setAttribute("aria-label", name);
        g.appendChild(s("line", { class: "pin-stem", x1: grp.base.x.toFixed(1), y1: grp.base.y.toFixed(1), x2: px.toFixed(1), y2: py.toFixed(1) }));
        if (p.manual) {
          g.appendChild(s("path", { class: "pin-shape", d: "M" + px.toFixed(1) + " " + (py - 9).toFixed(1) + " l9 9 l-9 9 l-9 -9 z" }));
        } else if (p.bookmark) {
          g.appendChild(s("rect", { class: "pin-shape", x: (px - 6.5).toFixed(1), y: (py - 6.5).toFixed(1), width: 13, height: 13, rx: 2.5 }));
        } else {
          g.appendChild(s("circle", { class: "pin-shape", cx: px.toFixed(1), cy: py.toFixed(1), r: 8 }));
        }
        clickable(g, function (ev) { openDrawer(p.item.key, ev.currentTarget); });
        pinLayer.appendChild(g);
      });
    });

    // Stops with collision-avoiding labels.
    function overlapArea(a, b) {
      var w = Math.min(a.x2, b.x2) - Math.max(a.x1, b.x1), hh = Math.min(a.y2, b.y2) - Math.max(a.y1, b.y1);
      return w > 0 && hh > 0 ? w * hh : 0;
    }
    // Keep labels readable when the SVG shrinks on phones: size text in SVG units so it renders near 12.5 px.
    var svgShownW = window.innerWidth < 760 ? Math.max(240, window.innerWidth - 50) : (window.innerWidth >= 1000 ? 640 : Math.min(760, window.innerWidth - 90));
    var labelFs = Math.max(13, Math.min(30, 12.5 * W / svgShownW));
    var timeFs = labelFs * 0.86;
    var fk = labelFs / 13;
    var stopLayer = s("g", { class: "map-stop-layer" });
    var labelLayer = s("g", { class: "map-label-layer" });
    placedStops.forEach(function (x) {
      var g = s("g", { class: "map-stop" });
      g.appendChild(s("circle", { class: "map-stop-dot", cx: x.p.x.toFixed(1), cy: x.p.y.toFixed(1), r: 7 }));
      g.appendChild(svgEl("text", { class: "map-stop-num", x: x.p.x.toFixed(1), y: (x.p.y + 3.5).toFixed(1), "text-anchor": "middle" }, String(x.st.index + 1)));
      stopLayer.appendChild(g);
    });
    placedStops.forEach(function (x) {
      var text = x.st.label;
      var timeText = x.st.arrive_ms !== null ? fmtTime(wallAtHost(sess, x.st.arrive_ms)) : "";
      var tw = Math.max(text.length * 7.1, timeText.length * 6.2) * fk + 6;
      var th = (timeText ? 30 : 16) * fk;
      var cands = [];
      [46, 62, 80, 100].forEach(function (d) {
        [[0, -1], [0, 1], [-1, 0], [1, 0], [-0.75, -0.75], [0.75, -0.75], [-0.75, 0.75], [0.75, 0.75]].forEach(function (dir) {
          cands.push({ dx: dir[0] * d, dy: dir[1] * d });
        });
      });
      var bestC = null, bestScore = Infinity;
      cands.forEach(function (c, ci) {
        var cx = x.p.x + c.dx, cy = x.p.y + c.dy;
        var anchor = c.dx < -8 ? "end" : c.dx > 8 ? "start" : "middle";
        var lx = anchor === "end" ? cx + 6 : anchor === "start" ? cx - 6 : cx;
        var x1 = anchor === "start" ? lx : anchor === "end" ? lx - tw : lx - tw / 2;
        var box = { x1: x1, x2: x1 + tw, y1: cy - 12 * fk, y2: cy - 12 * fk + th };
        var score = ci * 0.5;
        if (box.x1 < 4 || box.x2 > W - 4 || box.y1 < 4 || box.y2 > H - 4) score += 5000;
        obstacles.forEach(function (o) { score += overlapArea(box, o) * 2; });
        // Prefer labels that don't sit on the route: mild preference for vertical placement.
        if (score < bestScore) { bestScore = score; bestC = { box: box, lx: lx, y: cy, anchor: anchor }; }
      });
      obstacles.push(bestC.box);
      var ly = bestC.y;
      labelLayer.appendChild(s("line", { class: "map-label-leader", x1: x.p.x.toFixed(1), y1: x.p.y.toFixed(1), x2: ((bestC.box.x1 + bestC.box.x2) / 2).toFixed(1), y2: (ly - 4 * fk).toFixed(1) }));
      labelLayer.appendChild(svgEl("text", { class: "map-stop-label", x: bestC.lx.toFixed(1), y: ly.toFixed(1), "text-anchor": bestC.anchor, "font-size": labelFs.toFixed(1) }, text));
      if (timeText) labelLayer.appendChild(svgEl("text", { class: "map-stop-time", x: bestC.lx.toFixed(1), y: (ly + 13 * fk).toFixed(1), "text-anchor": bestC.anchor, "font-size": timeFs.toFixed(1) }, timeText));
    });
    svg.appendChild(stopLayer);
    svg.appendChild(pinLayer);
    svg.appendChild(labelLayer);
    return { svg: svg, unplaced: unplaced, visible: visible, geo: layout.geo };
  }

  function sessionPicker(id) {
    var sel = h("select", { id: id, class: "cfg-select map-session" }, state.sessions.map(function (ss, i) {
      var o = h("option", { value: i, text: ss.session.title });
      if (i === state.sessionIndex) o.selected = true;
      return o;
    }));
    sel.addEventListener("change", function () { state.sessionIndex = Number(sel.value) || 0; state.map.trail = null; renderAll(); });
    return h("label", { class: "map-session-wrap" }, [h("span", { class: "filter-label", text: "Session" }), sel]);
  }

  function renderMap() {
    var root = $("view-map");
    clear(root);
    var sess = session();
    var mode = locationMode();
    var stops = routeStops(sess);
    var isExample = state.source === "demo" || sess.is_example_data;

    root.appendChild(h("div", { class: "section-head map-head" }, [
      h("div", {}, [
        h("h1", { class: "section-title", id: "map-title", text: "Travel map" }),
        h("span", { class: "section-sub", text: "Where things were heard along your route. Drawn offline, no map tiles." })
      ]),
      sessionPicker("map-session-select")
    ]));
    root.appendChild(h("div", { class: "map-notes" }, [
      isExample ? h("span", { class: "mini-example", text: "Example data" }) : null,
      h("span", { class: "map-fictional", text: sess.route && sess.route.fictional ? "Fictional sample route — no GPS hardware connected" : "Location pins are optional" })
    ]));

    if (mode === "off") {
      root.appendChild(h("div", { class: "card empty", id: "map-off" }, [
        h("p", { text: "Location pinning is off." }),
        h("button", { type: "button", class: "btn", text: "Change in Config", on: { click: function () { showView("config"); } } })
      ]));
      return;
    }

    var pins = mapPins(sess);
    var repeats = repeatSightings(sess);
    if (state.map.trail && !repeats.some(function (g) { return g.key === state.map.trail; })) state.map.trail = null;

    // Filter bar
    var f = state.map;
    function chip(label, active, cls, onClick, extra) {
      return h("button", { type: "button", class: "chip " + (extra || "") + " " + (cls || ""), text: label, "aria-pressed": active ? "true" : "false", on: { click: onClick } });
    }
    var radioRow = h("div", { class: "filter-row" }, [h("span", { class: "filter-label", text: "Radio" })].concat(
      [["all", "All"]].concat(RADIOS.map(function (r) { return [r.key, r.name === "Bluetooth" ? "BLE" : r.name]; })).map(function (r) {
        return chip(r[1], f.radio === r[0], "", function () { f.radio = r[0]; renderMap(); });
      })));
    var urgRow = h("div", { class: "filter-row" }, [h("span", { class: "filter-label", text: "Urgency" })].concat(
      [["all", "Any"]].concat(URGENCY.slice().reverse().map(function (u) { return [u, cap(u)]; })).map(function (u) {
        return chip(u[1], f.urgency === u[0], u[0] !== "all" ? "u-" + u[0] : "", function () { f.urgency = u[0]; renderMap(); }, u[0] !== "all" ? "u-chip" : "");
      })));
    var toggles = h("div", { class: "filter-row" }, [
      h("span", { class: "filter-label", text: "Layers" }),
      chip("Show route line", f.showRoute, "", function () { f.showRoute = !f.showRoute; renderMap(); }),
      chip("Highlight repeat trail", f.highlightTrail, "", function () { f.highlightTrail = !f.highlightTrail; renderMap(); })
    ]);
    root.appendChild(h("div", { class: "card map-filters" }, [radioRow, urgRow, toggles]));

    var drawn = renderMapSvg(sess, stops, pins, repeats);
    var legend = h("div", { class: "map-legend" }, [
      ["red", "Red"], ["orange", "Orange"], ["yellow", "Yellow"], ["green", "Green"]
    ].map(function (u) { return h("span", { class: "legend-item" }, [h("span", { class: "legend-dot u-" + u[0] }), u[1]]); }).concat([
      h("span", { class: "legend-item" }, [h("span", { class: "legend-dot legend-bookmark" }), "Bookmark"]),
      h("span", { class: "legend-item" }, [h("span", { class: "legend-dot legend-manual" }), "Manual pin"]),
      h("span", { class: "legend-item" }, [h("span", { class: "legend-line" }), "Route"]),
      h("span", { class: "legend-item" }, [h("span", { class: "legend-line legend-trail" }), "Repeat trail"])
    ]));

    var labelOnly = stops.filter(function (st) { return st.lat === null || st.lon === null; });
    var sideInfo = h("div", { class: "map-side-notes" }, [
      mode === "labels" ? h("p", { class: "small muted", text: "Manual labels only: stops are spaced evenly in travel order, not by distance." }) : null,
      drawn.geo && labelOnly.length ? h("p", { class: "small muted", id: "map-label-only", text: "Label only (no coordinates): " + labelOnly.map(function (st) { return st.label; }).join(", ") + ". Kept in travel order; the dashed route segment passes through without placing it." }) : null,
      drawn.unplaced.length ? h("p", { class: "small muted", text: drawn.unplaced.length + " pin" + (drawn.unplaced.length === 1 ? "" : "s") + " at label-only stops " + (drawn.geo ? "not drawn on the coordinate map: " : "") + drawn.unplaced.map(function (p) { return p.loc.label; }).filter(function (v, i, a) { return a.indexOf(v) === i; }).join(", ") }) : null,
      h("p", { class: "small muted", text: "Tap a pin to open its details. Pin color is Urgency only." })
    ]);

    var trailNow = f.trail ? repeats.filter(function (g) { return g.key === f.trail; })[0] : null;
    var mapCard = h("div", { class: "card map-card" }, [
      trailNow && f.highlightTrail ? h("div", { class: "trail-banner", id: "trail-banner" }, [
        h("span", {}, ["Highlighting trail: ", h("strong", { text: trailNow.label })]),
        h("button", { type: "button", class: "btn btn-sm", text: "Clear", on: { click: function () { state.map.trail = null; renderMap(); } } })
      ]) : null,
      drawn.svg,
      legend,
      sideInfo
    ]);

    // Repeat list
    var list = h("div", { class: "repeat-list", id: "repeat-list" });
    if (!repeats.length) list.appendChild(h("p", { class: "small muted", text: "Nothing in this session was seen at two or more stops." }));
    repeats.forEach(function (g) {
      var active = f.trail === g.key;
      var main = h("button", { type: "button", class: "repeat-main", "aria-pressed": active ? "true" : "false", on: { click: function () {
        state.map.trail = active ? null : g.key;
        state.map.highlightTrail = true;
        renderMap();
        var mc = document.querySelector("#view-map .map-card");
        if (mc && state.map.trail && window.innerWidth < 760) mc.scrollIntoView({ block: "start" });
      } } }, [
        h("div", { class: "repeat-title" }, [h("span", { class: "radio-tag", text: RADIO_NAME[g.radio] === "Bluetooth" ? "BLE" : RADIO_NAME[g.radio] }), h("span", { class: "repeat-label", text: g.label })]),
        h("div", { class: "repeat-meta" }, [
          h("span", { text: g.stops.length + " stops" }),
          h("span", { text: fmtDur(g.last_ms - g.first_ms) + " span" }),
          h("span", { text: fmtKm(g.distance_km) })
        ]),
        h("div", { class: "repeat-stops", text: g.stops.map(function (st) { return st.label; }).join(" → ") }),
        h("div", { class: "repeat-hint", text: active ? "Trail highlighted on the map" : "Show trail on map" })
      ]);
      var open = h("button", { type: "button", class: "btn btn-sm repeat-open", text: "Details", "aria-label": "Open details for " + g.label, on: { click: function (ev) { openDrawer(g.detailKey, ev.currentTarget); } } });
      list.appendChild(h("div", { class: "repeat-item" + (active ? " is-active" : ""), "data-repeat": g.key }, [main, open]));
    });
    var repeatCard = h("div", { class: "card repeat-card" }, [
      h("div", { class: "cfg-card-head" }, [h("h2", { class: "card-title", text: "Seen across multiple stops" }), h("span", { class: "section-sub", text: "Computed from this session" })]),
      list,
      h("p", { class: "note repeat-disclaimer", text: "Seen at multiple stops doesn't prove tracking—check context (could be your own gear or common travel gear)." })
    ]);

    root.appendChild(h("div", { class: "map-layout" }, [mapCard, h("div", { class: "map-side" }, [repeatCard, dropPinCard(sess, stops)])]));

    // Stop list, including label-only stops
    root.appendChild(h("div", { class: "card stop-card" }, [
      h("h2", { class: "card-title", text: "Stops in travel order" }),
      h("ol", { class: "stop-list" }, stops.map(function (st) {
        var count = pins.filter(function (p) { return p.loc.stopIndex === st.index; }).length;
        return h("li", {}, [
          h("span", { class: "stop-n", text: String(st.index + 1) }),
          h("span", { class: "stop-name", text: st.label }),
          h("span", { class: "small muted", text: st.arrive_ms !== null ? fmtTime(wallAtHost(sess, st.arrive_ms)) : "" }),
          st.lat === null || st.lon === null ? h("span", { class: "label-only-tag", text: "Label only" }) : (mode === "labels" ? null : h("span", { class: "small muted mono", text: "coords recorded" })),
          h("span", { class: "small muted", text: count + " pin" + (count === 1 ? "" : "s") })
        ]);
      }))
    ]));
  }

  function dropPinCard(sess, stops) {
    var d = state.pinDraft;
    var label = h("input", { type: "text", id: "pin-label", class: "cfg-input", maxlength: String(PIN_LABEL_MAX), autocomplete: "off", placeholder: "e.g. Phone lost signal here" });
    label.value = d.label;
    label.addEventListener("input", function () { d.label = label.value; });
    var sel = h("select", { id: "pin-stop", class: "cfg-select" }, stops.map(function (st) {
      var o = h("option", { value: st.id, text: st.label + (st.lat === null ? " (label only)" : "") });
      if (st.id === d.stop) o.selected = true;
      return o;
    }));
    if (!d.stop && stops.length) d.stop = stops[0].id;
    sel.addEventListener("change", function () { d.stop = sel.value; });
    var only = h("input", { type: "checkbox", id: "pin-label-only" });
    only.checked = !!d.labelOnly || locationMode() === "labels";
    if (locationMode() === "labels") only.disabled = true;
    only.addEventListener("change", function () { d.labelOnly = only.checked; });
    var msg = h("p", { class: "small muted", id: "pin-msg" });
    var btn = h("button", { type: "button", class: "btn btn-primary", id: "pin-drop", text: "Drop a pin here", on: { click: function () {
      var text = cleanPinLabel(label.value).trim();
      if (!text) { msg.textContent = "Give the pin a short label first."; return; }
      var st = stops.filter(function (x) { return x.id === sel.value; })[0] || stops[0] || null;
      var useCoords = locationMode() === "coordinates" && !only.checked && st && st.lat !== null && st.lon !== null;
      state.pins.push({
        id: "p" + Date.now().toString(36) + Math.floor(Math.random() * 1e4).toString(36),
        session_id: sess.session.session_id,
        label: text,
        stop_label: st ? st.label : "",
        lat: useCoords ? st.lat : null,
        lon: useCoords ? st.lon : null,
        created_wall: new Date().toISOString()
      });
      savePins();
      d.label = "";
      renderMap();
      toast("Manual pin saved in this browser (preview)");
    } } });
    var mine = state.pins.filter(function (p) { return p.session_id === sess.session.session_id; });
    return h("div", { class: "card drop-card", id: "drop-pin-card" }, [
      h("div", { class: "cfg-card-head" }, [h("h2", { class: "card-title", text: "Drop a pin here" }), h("span", { class: "local-badge", text: "Local preview" })]),
      h("div", { class: "cfg-field" }, [h("label", { class: "cfg-label", for: "pin-label", text: "Pin label" }), label]),
      h("div", { class: "cfg-field" }, [h("label", { class: "cfg-label", for: "pin-stop", text: "Stop" }), sel]),
      h("label", { class: "check-row", for: "pin-label-only" }, [only, h("span", { text: "Label only (don't attach coordinates)" })]),
      h("div", { class: "btn-row" }, [btn]),
      msg,
      mine.length ? h("ul", { class: "pin-mine" }, mine.map(function (p) {
        return h("li", {}, [
          h("button", { type: "button", class: "ssid-btn", text: p.label, on: { click: function (ev) { openDrawer(sess.session.session_id + "/pin-" + p.id, ev.currentTarget); } } }),
          h("span", { class: "small muted", text: (p.stop_label || "") + (p.lat === null ? " · label only" : "") })
        ]);
      })) : null,
      h("p", { class: "local-note", text: "Saved only in this browser. Nothing is sent to the device." })
    ]);
  }

  function renderManualPinDetail(body, it) {
    var id = String(it.key).split("/pin-")[1];
    var p = state.pins.filter(function (x) { return x.id === id; })[0];
    body.appendChild(h("h2", { class: "d-title", id: "drawer-title", text: "Manual pin" }));
    if (!p) { body.appendChild(h("p", { text: "This pin was cleared." })); return; }
    body.appendChild(h("div", { class: "d-sub" }, [h("span", { text: p.stop_label || "No stop" }), h("span", { text: p.lat === null ? "Label only" : "Coordinates attached" })]));
    body.appendChild(h("p", { class: "saved-note", id: "manual-pin-label", text: p.label }));
    body.appendChild(h("div", { class: "btn-row" }, [
      h("button", { type: "button", class: "btn", text: "Remove this pin", on: { click: function () {
        state.pins = state.pins.filter(function (x) { return x.id !== p.id; });
        savePins();
        closeDrawer();
        renderView(state.view);
        toast("Manual pin removed");
      } } })
    ]));
    body.appendChild(h("p", { class: "local-note", text: "Local preview pin, stored only in this browser." }));
  }

  // Evidence export privacy: strip coordinates unless the user turned stripping off.
  function stripCoordinates(value) {
    if (Array.isArray(value)) return value.map(stripCoordinates);
    if (value && typeof value === "object") {
      var out = {};
      Object.keys(value).forEach(function (k) {
        if (k === "lat" || k === "lon" || k === "accuracy_m") out[k] = null;
        else out[k] = stripCoordinates(value[k]);
      });
      return out;
    }
    return value;
  }

  function locationPrivacyCard(cfg) {
    var lc = cfg.location;
    var clearBtn;
    if (state.clearPinsArmed) {
      clearBtn = h("span", { class: "btn-row" }, [
        h("button", { type: "button", class: "btn btn-danger-soft", id: "cfg-pins-yes", text: "Yes, clear pins", on: { click: function () {
          state.pins = []; savePins(); state.clearPinsArmed = false; toast("Saved preview pins cleared"); rerenderConfig();
        } } }),
        h("button", { type: "button", class: "btn", id: "cfg-pins-no", text: "Cancel", on: { click: function () { state.clearPinsArmed = false; rerenderConfig(); } } })
      ]);
    } else {
      clearBtn = h("button", { type: "button", class: "btn", id: "cfg-clear-pins", text: "Clear saved preview pins", on: { click: function () { state.clearPinsArmed = true; rerenderConfig(); } } });
    }
    return h("div", { class: "card cfg-card", id: "cfg-location" }, [
      h("div", { class: "cfg-card-head" }, [h("h2", { class: "card-title", text: "Location & Privacy" }), h("span", { class: "local-badge", text: "Local preview" })]),
      h("div", { class: "cfg-field" }, [
        h("span", { class: "cfg-label", text: "Location pinning mode" }),
        choice(LOCATION_MODES, lc.mode, function (m) { state.config.location.mode = m; configChanged("Location mode: " + m); rerenderConfig(); }, "Location pinning mode", "loc-choice"),
        h("div", { class: "profile-desc", id: "cfg-loc-help", text: LOCATION_MODE_HELP[lc.mode] })
      ]),
      cfgRow("Strip GPS coordinates on JSON export", lc.strip_export ? "On (default): evidence downloads keep stop labels but remove lat/lon" : "Off: evidence downloads include lat/lon. Turn on before sharing publicly.",
        switchEl({ id: "cfg-strip-gps", on: lc.strip_export, label: "Strip GPS coordinates on JSON export", onChange: function (v) { state.config.location.strip_export = v; configChanged(v ? "GPS coordinates will be stripped on export" : "GPS coordinates will be included in exports"); rerenderConfig(); } })),
      cfgRow("Saved preview pins", state.pins.length + " manual pin" + (state.pins.length === 1 ? "" : "s") + " stored in this browser", clearBtn),
      state.clearPinsArmed ? h("p", { class: "small muted", text: "Remove all manual pins dropped on the Map? Recorded session data is not affected." }) : null,
      h("p", { class: "note", text: "Location is optional and never changes Urgency or Confidence. Seeing something at several stops is an observation, not proof of tracking." })
    ]);
  }

  // ---------------------------------------------------------------- Boot
  function boot() {
    var saved = null;
    try { saved = localStorage.getItem(THEME_KEY); } catch (e) { /* ignore */ }
    setTheme(saved === "light" ? "light" : "dark");
    state.config = loadConfig();
    applyIdentity();
    window.addEventListener("storage", function (ev) { if (ev.key === CONFIG_KEY) { state.config = loadConfig(); applyIdentity(); renderView(state.view); } });
    var mapResizeTimer = null;
    var mapWasNarrow = window.innerWidth < 760;
    window.addEventListener("resize", function () {
      var narrow = window.innerWidth < 760;
      if (narrow === mapWasNarrow || state.view !== "map") { mapWasNarrow = narrow; return; }
      mapWasNarrow = narrow;
      if (mapResizeTimer) clearTimeout(mapResizeTimer);
      mapResizeTimer = setTimeout(function () { if (state.view === "map") renderMap(); }, 150);
    });
    window.addEventListener("hashchange", function () {
      var t = parseHash(location.hash);
      if (t.view === "radio") state.radioKey = t.radio;
      showView(t.view);
      if (t.tune) goConfig(t.tune);
    });
    $("theme-toggle").addEventListener("click", toggleTheme);
    Array.prototype.forEach.call(document.querySelectorAll(".nav-btn"), function (b) {
      b.addEventListener("click", function () { showView(b.getAttribute("data-view")); });
    });
    $("drawer-close").addEventListener("click", closeDrawer);
    $("drawer-backdrop").addEventListener("click", closeDrawer);
    document.addEventListener("keydown", function (ev) { if (ev.key === "Escape" && !$("drawer").hidden) closeDrawer(); });

    loadData().then(function () {
      var isExample = state.source === "demo";
      $("example-banner").hidden = !isExample;
      if (isExample) $("example-text").textContent = "Sample sessions for preview. Nothing here came from a real radio.";
      var t = parseHash(location.hash);
      if (t.view === "radio") state.radioKey = t.radio;
      updateSourceBadge();
      startLiveRefresh();
      showView(t.view);
      if (t.tune) goConfig(t.tune);
    });
  }

  if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", boot);
  else boot();
})();
