// Wireframe helpers: fake samples, waveforms, rows.
const SAMPLES = [
  ["drum-hitnormal.ogg", "midorijeon [BASIC] Anime", "Kick", "k", "drum-hitnormal", "0.31s", "2024-03-02", 1],
  ["normal-hitclap.ogg", "midorijeon [N-HC KICKS] Anime", "Kick", "k", "normal-hitclap", "0.28s", "2024-03-02", 0],
  ["Kick.wav", "Drum-Hitnormal Practice 1", "Kick", "k", "normal-hitnormal", "0.42s", "2017-05-11", 1],
  ["soft-hitclap.ogg", "midorijeon [BASIC] Anime", "Snare", "sn", "soft-hitclap", "0.36s", "2024-03-02", 0],
  ["Snare.wav", "Drum-Hitnormal Practice 1", "Snare", "sn", "normal-hitclap", "0.39s", "2017-05-11", 0],
  ["kick_punchy_02.wav", "Lasse (folder)", "Kick", "k", "-", "0.25s", "2021-01-14", 1],
  ["snare_tight.wav", "Lasse (folder)", "Snare", "sn", "-", "0.33s", "2021-01-14", 0],
  ["drum-hitwhistle.ogg", "midorijeon [BASIC] Anime", "Hat", "h", "drum-hitwhistle", "0.12s", "2024-03-02", 0],
  ["HHOpen.wav", "Drum-Hitnormal Practice 1", "Hat", "h", "drum-hitwhistle", "0.61s", "2017-05-11", 0],
  ["soft-hitfinish.ogg", "midorijeon [BASIC] Anime", "Cymbal", "c", "soft-hitfinish", "1.85s", "2024-03-02", 0],
  ["Tom1.wav", "Drum-Hitnormal Practice 1", "Tom", "t", "drum-hitclap", "0.44s", "2017-05-11", 0],
  ["clap_dry.wav", "Net0 (folder)", "Clap", "sn", "-", "0.21s", "2020-08-30", 0],
  ["drum-hitnormal2.ogg", "midorijeon [BASIC] Electronic", "Kick", "k", "drum-hitnormal2", "0.29s", "2024-03-02", 0],
  ["CrashLeft.wav", "Drum-Hitnormal Practice 1", "Cymbal", "c", "soft-hitfinish", "2.10s", "2017-05-11", 0],
  ["soft-hitnormal.wav", "Net0 (folder)", "Hat", "h", "soft-hitnormal", "0.09s", "2020-08-30", 0],
];
function wave(n, seed, w) {
  let s = seed * 9301 + 49297, out = "";
  for (let i = 0; i < n; i++) {
    s = (s * 9301 + 49297) % 233280;
    const env = Math.exp(-i / (n * 0.35));
    const h = Math.max(2, Math.round((0.45 + 0.55 * (s / 233280)) * Math.min(1, i / 2 + 0.3) * env * 22));
    out += `<i style="height:${h}px;width:${w || 3}px"></i>`;
  }
  return `<div class="wave">${out}</div>`;
}
function rows(el, opts) {
  const o = Object.assign({ h: 40, wave: 30, sel: 2, star: true, sub: true, slot: true, date: true, count: 12 }, opts);
  let html = "";
  SAMPLES.slice(0, o.count).forEach((r, i) => {
    const [name, pack, role, rc, slot, len, date, fav] = r;
    html += `<div class="row ${i === o.sel ? "s" : ""}" style="height:${o.h}px">` +
      (o.star ? `<span class="${fav ? "star" : "star0"}">${fav ? "★" : "☆"}</span>` : "") +
      `<span style="color:var(--muted);font-size:11px">▶</span>` +
      `<div style="width:${o.wave * 4}px">${wave(o.wave, i + 3)}</div>` +
      `<div style="flex:1;min-width:0;overflow:hidden;white-space:nowrap"><div class="name" style="font-size:${o.sub ? 12.5 : 12}px">${name}</div>` +
      (o.sub ? `<div class="meta">${pack}</div>` : "") + `</div>` +
      `<span class="role ${rc}">${role}</span>` +
      (o.slot ? `<span class="mono" style="width:120px">${slot}</span>` : "") +
      `<span class="mono" style="width:40px;text-align:right">${len}</span>` +
      (o.date ? `<span class="mono" style="width:78px;text-align:right">${date}</span>` : "") +
      `</div>`;
  });
  el.innerHTML = html;
}
