// Special themes other than winter (Noël, Pâques, Printemps, Été, Automne, Halloween), the custom themes made on the
// admin website, and the one controller app.js drives for every special theme: window.themes.configure({ theme,
// custom }) and pause(true/false). Winter stays in winter.js (its snow physics); the other themes draw on the same
// canvas (#winter-snow, which never takes clicks), never over the All the Mod logo or title, and only one theme runs
// at a time.
// Cheap on purpose: a few dozen to ~200 sprites, pre-rendered once; nothing runs while the game is open.
(() => {
  const canvas = document.getElementById('winter-snow');
  const ctx = canvas.getContext('2d');
  const reduce = matchMedia('(prefers-reduced-motion: reduce)').matches;
  const TAU = Math.PI * 2;
  const rand = (a, b) => a + Math.random() * (b - a);
  const pick = (list) => list[Math.floor(Math.random() * list.length)];

  let W = innerWidth, H = innerHeight, dpr = 1;
  let theme = null; // the season running here (winter is not one of them; 'custom' for a custom theme)
  let customId = null; // the custom theme's id while one runs
  let scene = null;
  let paused = false;
  let running = false;
  const density = 1; // the built-ins' amount (Paramètres > Quantité was removed: always « Normale »)
  let excluded = []; // logo and title rectangles: nothing is drawn there
  let uiRects = []; // buttons, cards, banners, status line: solid shapes (leaves, petals, eggs, bats...) are not drawn there
  let anchors = {}; // where some decorations go (next to the brand, the news title...)
  const perf = { frames: 0, ms: 0 };

  // ---------- Sprites (drawn once, then copied with drawImage) ----------

  const SCALE = 2;
  function sprite(w, h, draw) {
    const c = document.createElement('canvas');
    c.width = Math.ceil(w * SCALE);
    c.height = Math.ceil(h * SCALE);
    const g = c.getContext('2d');
    g.scale(SCALE, SCALE);
    draw(g, w, h);
    c.w = w;
    c.h = h;
    return c;
  }
  const glowCache = new Map();
  function glow(color, r, inner = 0.15) {
    const key = `${color}|${r}|${inner}`;
    if (!glowCache.has(key)) {
      glowCache.set(key, sprite(r * 2, r * 2, (g) => {
        const grad = g.createRadialGradient(r, r, 0, r, r, r);
        grad.addColorStop(0, color);
        grad.addColorStop(inner, color);
        grad.addColorStop(1, 'rgba(0,0,0,0)');
        g.fillStyle = grad;
        g.fillRect(0, 0, r * 2, r * 2);
      }));
    }
    return glowCache.get(key);
  }
  // A sprite centred on (x, y), turned by `rot`, squashed by sx / sy (a petal or a leaf flipping over).
  function put(img, x, y, size, rot = 0, sx = 1, sy = 1, alpha = 1) {
    const k = size / Math.max(img.w, img.h);
    ctx.globalAlpha = alpha;
    ctx.setTransform(dpr * k * sx * Math.cos(rot), dpr * k * sx * Math.sin(rot), -dpr * k * sy * Math.sin(rot), dpr * k * sy * Math.cos(rot), dpr * x, dpr * y);
    ctx.drawImage(img, -img.w / 2, -img.h / 2, img.w, img.h);
  }
  function resetTransform() {
    ctx.globalAlpha = 1;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
  }

  // ---------- Christmas: gentle snow, a garland of blinking lights, twinkling gold stars ----------

  const BULB_COLORS = ['#ff4d5e', '#3ddc84', '#ffd24d', '#5ab4ff', '#ff8a3d'];
  function bulbSprite(c) {
    return sprite(8, 12, (g) => {
      const grad = g.createRadialGradient(3, 5, 0.5, 4, 7, 6);
      grad.addColorStop(0, '#fff');
      grad.addColorStop(0.35, c);
      grad.addColorStop(1, c);
      g.fillStyle = grad;
      g.beginPath();
      g.ellipse(4, 7.5, 3.2, 4.4, 0, 0, TAU);
      g.fill();
      g.fillStyle = '#5b6470';
      g.fillRect(2.6, 0.5, 2.8, 3);
    });
  }
  function starSprite(color = '#ffe08a') {
    return sprite(24, 24, (g) => {
      g.fillStyle = color;
      g.beginPath();
      for (let k = 0; k < 8; k++) {
        const a = (k * Math.PI) / 4 - Math.PI / 2, r = k % 2 ? 2.6 : 12;
        g.lineTo(12 + Math.cos(a) * r, 12 + Math.sin(a) * r);
      }
      g.fill();
    });
  }
  // A garland of blinking lights (g: { bulbColors, bulbs }, given wire and lights here)
  function layoutGarland(g) {
    // the garland hangs along the top, from after the title bar's name to just before the window buttons
    const x0 = anchors.brandRight + 14, x1 = Math.max(x0 + 120, anchors.controlsLeft - 12), span = x1 - x0;
    const loops = Math.max(2, Math.round(span / 170)), seg = span / loops;
    g.wire = [];
    for (let x = x0; x <= x1 + 0.5; x += 4) g.wire.push([x, 1 + 13 * Math.sin(Math.PI * (((x - x0) % seg) / seg))]);
    g.lights = [];
    let i = 0;
    for (let x = x0 + 14; x < x1 - 4; x += 30, i++) {
      const y = 1 + 13 * Math.sin(Math.PI * (((x - x0) % seg) / seg));
      g.lights.push({ x, y, c: i % g.bulbColors.length, group: i % 3, tilt: rand(-0.25, 0.25) });
    }
  }
  function drawGarland(g, t) {
    // dark green wire, then bulbs that fade in and out in three groups
    ctx.strokeStyle = '#1f4a33';
    ctx.lineWidth = 1.6;
    ctx.beginPath();
    g.wire.forEach(([x, y], i) => (i ? ctx.lineTo(x, y) : ctx.moveTo(x, y)));
    ctx.stroke();
    for (const l of g.lights) {
      const on = 0.25 + 0.75 * (0.5 + 0.5 * Math.sin(t * 0.03 + l.group * 2.1));
      put(g.bulbs[l.c], l.x, l.y + 6, 12, l.tilt, 1, 1, 0.45 + on * 0.55);
    }
  }
  function softGarland(g, t) {
    for (const l of g.lights) {
      const on = 0.25 + 0.75 * (0.5 + 0.5 * Math.sin(t * 0.03 + l.group * 2.1));
      put(glow(g.bulbColors[l.c], 16, 0.05), l.x, l.y + 9, 40, 0, 1, 1, on * 0.6);
    }
  }

  const christmas = {
    init(s) {
      s.flakes = [];
      s.stars = [];
      s.bulbColors = BULB_COLORS;
      s.bulbs = s.bulbColors.map(bulbSprite);
      s.star = starSprite();
    },
    layout(s) {
      layoutGarland(s);
    },
    count: () => Math.round(110 * density),
    spawn: (s, y) => ({ x: rand(0, W), y: y ?? rand(-30, -5), r: rand(0.9, 2.5), vy: rand(0.35, 0.85), sway: rand(0, TAU), amp: rand(0.15, 0.45) }),
    step(s, f, t) {
      for (const p of s.flakes) {
        p.sway += 0.02 * f;
        p.y += p.vy * f;
        p.x += Math.sin(p.sway) * p.amp * f;
        if (p.y > H + 5) Object.assign(p, this.spawn(s));
      }
      if (s.stars.length < 2 + density * 2 && Math.random() < 0.012 * f) {
        s.stars.push({ x: rand(30, W - 30), y: rand(70, H * 0.62), size: rand(12, 20), life: rand(110, 200), age: 0, spin: rand(-0.01, 0.01) });
      }
      for (let i = s.stars.length - 1; i >= 0; i--) if ((s.stars[i].age += f) > s.stars[i].life) s.stars.splice(i, 1);
    },
    draw(s, t) {
      ctx.fillStyle = 'rgba(240, 248, 255, 0.8)';
      ctx.beginPath();
      for (const p of s.flakes) { ctx.moveTo(p.x + p.r, p.y); ctx.arc(p.x, p.y, p.r, 0, TAU); }
      ctx.fill();
      drawGarland(s, t);
      for (const st of s.stars) {
        const a = Math.sin((Math.PI * st.age) / st.life);
        put(s.star, st.x, st.y, st.size * (0.6 + 0.4 * a), st.age * st.spin, 1, 1, a);
      }
      resetTransform();
    },
    soft(s, t) {
      ctx.globalCompositeOperation = 'lighter';
      softGarland(s, t);
      for (const st of s.stars) {
        const a = Math.sin((Math.PI * st.age) / st.life);
        put(glow('rgba(255, 210, 110, 0.9)', 20, 0.02), st.x, st.y, st.size * 2.6, 0, 1, 1, a * 0.5);
      }
      ctx.globalCompositeOperation = 'source-over';
      resetTransform();
    },
  };

  // ---------- Easter: pastel confetti and petals, decorated eggs bobbing in the grass ----------

  const PASTELS = ['#ffc4d6', '#c3f0d6', '#fff1a8', '#cbd6ff', '#e6cdff', '#ffd9b8'];
  function eggSprite(base, stripe, dots) {
    return sprite(20, 26, (g) => {
      const path = new Path2D('M10 1 C 16 1 19.5 12 19.5 17 C 19.5 22.5 15.5 25.5 10 25.5 C 4.5 25.5 0.5 22.5 0.5 17 C 0.5 12 4 1 10 1 Z');
      g.fillStyle = base;
      g.fill(path);
      g.save();
      g.clip(path);
      g.strokeStyle = stripe;
      g.lineWidth = 2.2;
      g.beginPath();
      for (let x = -1; x <= 21; x += 3) g.lineTo(x, x % 6 === 2 ? 12 : 15);
      g.stroke();
      g.fillStyle = stripe;
      g.fillRect(0, 19.5, 20, 2);
      g.fillStyle = dots;
      for (const [x, y] of [[6, 7], [13, 6], [10, 9.5], [5, 23], [15, 23]]) { g.beginPath(); g.arc(x, y, 1.2, 0, TAU); g.fill(); }
      // light from the top left
      const shine = g.createRadialGradient(6, 8, 0, 6, 8, 14);
      shine.addColorStop(0, 'rgba(255,255,255,0.45)');
      shine.addColorStop(1, 'rgba(255,255,255,0)');
      g.fillStyle = shine;
      g.fillRect(0, 0, 20, 26);
      const shade = g.createLinearGradient(0, 0, 20, 26);
      shade.addColorStop(0.55, 'rgba(60,30,80,0)');
      shade.addColorStop(1, 'rgba(60,30,80,0.28)');
      g.fillStyle = shade;
      g.fillRect(0, 0, 20, 26);
      g.restore();
    });
  }
  const confettiSprites = (c) => [
    sprite(10, 6, (g) => { g.fillStyle = c; g.beginPath(); g.roundRect(0.5, 0.5, 9, 5, 2); g.fill(); }),
    sprite(10, 10, (g) => { g.fillStyle = c; g.beginPath(); g.ellipse(5, 5, 3, 4.6, 0, 0, TAU); g.fill(); }),
  ];
  // base, stripes, dots
  const EGGS = [
    ['#ffc4d6', '#a98bff', '#ffffff'],
    ['#c3f0d6', '#ff9fbf', '#fff6b0'],
    ['#fff1a8', '#7cc4ff', '#ff9fbf'],
    ['#e6cdff', '#5fd3a0', '#ffffff'],
    ['#cbd6ff', '#ffb36b', '#ffffff'],
  ];
  const easter = {
    init(s) {
      s.flakes = [];
      s.shapes = PASTELS.flatMap(confettiSprites);
      s.eggImgs = EGGS.map((e) => eggSprite(...e));
    },
    layout(s) {
      // up to 5 eggs resting in the free space just above the bottom bar (like Rust: between the title and the
      // button), never on the JOUER button, the account or the status line
      const spots = [];
      s.eggY = anchors.barTop - 20;
      for (let x = 40; x < W - 40; x += 72) {
        const egg = { x: x - 22, y: s.eggY - 22, w: 44, h: 50 };
        if (![...uiRects, ...excluded].some((r) => overlaps(r, egg))) spots.push(x);
      }
      const chosen = spots.length <= 5 ? spots : [0, 1, 2, 3, 4].map((i) => spots[Math.round((i * (spots.length - 1)) / 4)]);
      s.eggs = chosen.map((x, i) => ({
        x: x + rand(-8, 8),
        img: s.eggImgs[i % s.eggImgs.length],
        size: rand(26, 32),
        phase: rand(0, TAU),
        speed: rand(0.025, 0.04),
      }));
      // a strip of soft grass along the bottom, drawn once per size
      s.grass = document.createElement('canvas');
      s.grass.width = Math.ceil(W * dpr);
      s.grass.height = Math.ceil(16 * dpr);
      const g = s.grass.getContext('2d');
      g.scale(dpr, dpr);
      for (let x = -2; x < W + 2; x += 2.5) {
        const h = 5 + Math.random() * 9;
        g.strokeStyle = pick(['rgba(150, 222, 170, 0.75)', 'rgba(120, 200, 150, 0.7)', 'rgba(185, 236, 190, 0.7)']);
        g.lineWidth = 1.6;
        g.beginPath();
        g.moveTo(x, 16);
        g.quadraticCurveTo(x + rand(-2, 2), 16 - h / 2, x + rand(-3, 3), 16 - h);
        g.stroke();
      }
    },
    count: () => Math.round(70 * density),
    spawn: (s, y) => ({ x: rand(0, W), y: y ?? rand(-30, -5), img: pick(s.shapes), size: rand(8, 13), vy: rand(0.3, 0.65), vx: rand(-0.2, 0.2), rot: rand(0, TAU), vr: rand(-0.04, 0.04), flip: rand(0, TAU), vf: rand(0.03, 0.08), sway: rand(0, TAU) }),
    step(s, f) {
      for (const p of s.flakes) {
        p.sway += 0.015 * f;
        p.flip += p.vf * f;
        p.rot += p.vr * f;
        p.y += p.vy * f;
        p.x += (p.vx + Math.sin(p.sway) * 0.4) * f;
        if (p.y > H + 10) Object.assign(p, this.spawn(s));
      }
    },
    draw(s, t) {
      for (const p of s.flakes) put(p.img, p.x, p.y, p.size, p.rot, 1, Math.cos(p.flip), 0.9);
      for (const e of s.eggs) {
        const bob = Math.sin(t * e.speed + e.phase);
        put(glow('rgba(0, 0, 0, 0.5)', 12, 0.4), e.x, s.eggY + e.size / 2 + 1, 30 - bob * 4, 0, 1, 0.22, 0.8); // shadow
        put(e.img, e.x, s.eggY - (bob + 1) * 3, e.size, bob * 0.12);
      }
      resetTransform();
      ctx.drawImage(s.grass, 0, H - 16, W, 16);
    },
  };

  // ---------- Spring: cherry blossom petals with sway and spin ----------

  const PETALS = ['#ffc6d9', '#ffd9e6', '#f9a9c6', '#ffe8ef'];
  function petalSprite(c, base = '#f08bb0') {
    return sprite(12, 12, (g) => {
      const grad = g.createLinearGradient(6, 1, 6, 11);
      grad.addColorStop(0, c);
      grad.addColorStop(1, base);
      g.fillStyle = grad;
      g.beginPath();
      // a petal with the little notch at its tip
      g.moveTo(6, 11.5);
      g.bezierCurveTo(0.5, 8, 1, 2, 4.2, 0.8);
      g.lineTo(6, 2.4);
      g.lineTo(7.8, 0.8);
      g.bezierCurveTo(11, 2, 11.5, 8, 6, 11.5);
      g.fill();
    });
  }
  const spring = {
    init(s) {
      s.flakes = [];
      s.petals = PETALS.map((c) => petalSprite(c));
      s.gust = 0;
      s.gustTarget = 0;
      s.nextGust = rand(240, 480);
    },
    count: () => Math.round(80 * density),
    spawn: (s, y) => ({ x: rand(-40, W), y: y ?? rand(-30, -5), img: pick(s.petals), size: rand(8, 14), vy: rand(0.4, 0.85), rot: rand(0, TAU), vr: rand(-0.03, 0.03), flip: rand(0, TAU), vf: rand(0.02, 0.06), sway: rand(0, TAU), amp: rand(0.3, 0.9), vx: 0 }),
    step(s, f) {
      if ((s.nextGust -= f) < 0) { s.gustTarget = s.gustTarget ? 0 : rand(0.8, 1.6); s.nextGust = s.gustTarget ? rand(100, 200) : rand(300, 600); }
      s.gust += (s.gustTarget - s.gust) * 0.01 * f;
      for (const p of s.flakes) {
        p.sway += 0.018 * f;
        p.flip += p.vf * f;
        p.rot += (p.vr + s.gust * 0.01) * f;
        p.vx += (s.gust * (0.6 + p.size / 20) - p.vx) * 0.03 * f;
        p.y += p.vy * f;
        p.x += (p.vx + Math.sin(p.sway) * p.amp) * f;
        if (p.y > H + 10 || p.x > W + 30) Object.assign(p, this.spawn(s));
      }
    },
    draw(s) {
      for (const p of s.flakes) put(p.img, p.x, p.y, p.size, p.rot, Math.cos(p.flip) * 0.8 + 0.2 * Math.sign(Math.cos(p.flip) || 1), 1, 0.9);
      resetTransform();
    },
  };

  // ---------- Summer: sun glow and slow rays from the top right corner, floating sparkles and pollen ----------

  function raySprite(rgb) {
    return sprite(60, 400, (g) => {
      const grad = g.createLinearGradient(0, 0, 0, 400);
      grad.addColorStop(0, `rgba(${rgb}, 0.9)`);
      grad.addColorStop(1, `rgba(${rgb}, 0)`);
      g.fillStyle = grad;
      g.beginPath();
      g.moveTo(28, 0);
      g.lineTo(32, 0);
      g.lineTo(60, 400);
      g.lineTo(0, 400);
      g.fill();
    });
  }
  const makeRays = () => Array.from({ length: 6 }, (_, i) => ({ base: 0.5 + i * 0.2, phase: rand(0, TAU), speed: rand(0.002, 0.004), width: rand(0.7, 1.4), alpha: rand(0.04, 0.08) }));
  // A sun glow in a top corner (side 1: right, -1: left), with slow rays when `rays` is given. Inside 'lighter'.
  function drawSun(t, side, outer, core, ray, rays) {
    const sx = side > 0 ? W + 30 : -30, sy = -40;
    put(glow(outer, 200, 0.1), sx, sy, Math.min(W, 900) * 0.9, 0, 1, 1, 0.75 + 0.1 * Math.sin(t * 0.01));
    put(glow(core, 60, 0.25), sx, sy, 220, 0, 1, 1, 0.8);
    const len = Math.hypot(W, H) * 1.1;
    for (const r of rays || []) {
      const a = side * (r.base + Math.sin(t * r.speed + r.phase) * 0.06); // angle from straight down, towards the window
      ctx.globalAlpha = r.alpha * (0.7 + 0.3 * Math.sin(t * r.speed * 3 + r.phase));
      ctx.setTransform(dpr * Math.cos(a) * r.width * 3, dpr * Math.sin(a) * r.width * 3, -dpr * Math.sin(a) * (len / 400), dpr * Math.cos(a) * (len / 400), dpr * sx, dpr * sy);
      ctx.drawImage(ray, -30, 0, 60, 400);
    }
  }
  const summer = {
    init(s) {
      s.flakes = [];
      s.ray = raySprite('255, 226, 150');
      s.rays = makeRays();
    },
    count: () => Math.round(55 * density),
    spawn: (s, y) => {
      const firefly = Math.random() < 0.35;
      return { x: rand(0, W), y: y ?? H + rand(0, 20), r: firefly ? rand(1.8, 2.6) : rand(0.8, 1.6), vy: -rand(0.12, 0.35), wander: rand(0, TAU), tw: rand(0, TAU), firefly };
    },
    step(s, f) {
      for (const p of s.flakes) {
        p.wander += rand(-0.08, 0.08) * f;
        p.tw += (p.firefly ? 0.05 : 0.08) * f;
        p.x += Math.cos(p.wander) * 0.3 * f;
        p.y += (p.vy + Math.sin(p.wander) * 0.15) * f;
        if (p.y < -10 || p.x < -20 || p.x > W + 20) Object.assign(p, this.spawn(s));
      }
    },
    draw() {},
    soft(s, t) {
      ctx.globalCompositeOperation = 'lighter';
      drawSun(t, 1, 'rgba(255, 190, 90, 0.5)', 'rgba(255, 245, 210, 0.9)', s.ray, s.rays);
      for (const p of s.flakes) {
        const a = 0.35 + 0.65 * (0.5 + 0.5 * Math.sin(p.tw));
        if (p.firefly) put(glow('rgba(255, 220, 110, 0.9)', 10, 0.1), p.x, p.y, p.r * 9, 0, 1, 1, a * 0.7);
        put(glow('rgba(255, 250, 225, 1)', 4, 0.5), p.x, p.y, p.r * 2.4, 0, 1, 1, a);
      }
      ctx.globalCompositeOperation = 'source-over';
      resetTransform();
    },
  };

  // ---------- Fall: maple leaves tumbling in the wind, a few resting at the bottom ----------

  function leafSprite(color, vein) {
    return sprite(24, 24, (g) => {
      g.translate(12, 12);
      g.fillStyle = color;
      g.beginPath();
      // five pointed lobes around the stem
      g.moveTo(0, 6);
      for (const [deg, r] of [[110, 4], [160, 8.5], [-175, 5], [-145, 10], [-125, 5], [-90, 11.5], [-55, 5], [-35, 10], [-5, 5], [20, 8.5], [70, 4]]) {
        g.lineTo(Math.cos((deg * Math.PI) / 180) * r, Math.sin((deg * Math.PI) / 180) * r);
      }
      g.closePath();
      g.fill();
      g.strokeStyle = vein;
      g.lineWidth = 0.8;
      g.beginPath();
      g.moveTo(0, 11);
      g.lineTo(0, 6);
      for (const deg of [-90, -145, -35, 160, 20]) { g.moveTo(0, 2); g.lineTo(Math.cos((deg * Math.PI) / 180) * 7, Math.sin((deg * Math.PI) / 180) * 7); }
      g.stroke();
    });
  }
  const fall = {
    init(s) {
      s.flakes = [];
      s.leaves = [
        leafSprite('#e8762b', '#b14e17'),
        leafSprite('#d2402e', '#8e2418'),
        leafSprite('#9a6230', '#6a3f1b'),
        leafSprite('#e6a634', '#a8701a'),
        leafSprite('#f08d3c', '#b65d1c'),
      ];
      s.ground = [];
      s.wind = 0.3;
      s.windTarget = 0.3;
      s.nextGust = rand(200, 400);
    },
    count: () => Math.round(42 * density),
    spawn: (s, y) => ({ x: rand(-60, W), y: y ?? rand(-40, -10), img: pick(s.leaves), size: rand(16, 27), vy: rand(0.55, 1.05), vx: 0, rot: rand(0, TAU), vr: rand(-0.04, 0.04), flip: rand(0, TAU), vf: rand(0.03, 0.07), sway: rand(0, TAU) }),
    step(s, f) {
      if ((s.nextGust -= f) < 0) {
        const gust = s.windTarget < 1;
        s.windTarget = gust ? rand(1.8, 3.2) : rand(0.1, 0.5);
        s.nextGust = gust ? rand(80, 160) : rand(240, 520);
      }
      s.wind += (s.windTarget - s.wind) * 0.012 * f;
      for (const p of s.flakes) {
        p.sway += 0.03 * f;
        p.flip += p.vf * f * (1 + s.wind * 0.3);
        p.rot += (p.vr + s.wind * 0.006) * f;
        p.vx += (s.wind * (14 / p.size) - p.vx) * 0.02 * f;
        p.x += (p.vx + Math.sin(p.sway) * 0.8) * f;
        p.y += (p.vy + Math.cos(p.sway * 0.7) * 0.25) * f;
        const rest = H - 4 - p.size * 0.25;
        if (p.y > rest) {
          if (s.ground.length < 10 + 14 * density && Math.random() < 0.6) s.ground.push({ x: p.x, y: rest + rand(-2, 2), img: p.img, size: p.size, rot: rand(-0.8, 0.8) + Math.PI / 2 * Math.round(rand(-1, 1)), flat: rand(0.45, 0.7), age: 0, life: rand(900, 1800) });
          Object.assign(p, this.spawn(s));
        } else if (p.x > W + 40) Object.assign(p, this.spawn(s));
      }
      for (let i = s.ground.length - 1; i >= 0; i--) {
        const l = s.ground[i];
        l.age += f;
        if (s.wind > 2.2) l.x += (s.wind - 2.2) * 0.4 * f; // strong gusts push resting leaves along
        if (l.age > l.life || l.x > W + 30) s.ground.splice(i, 1);
      }
    },
    draw(s) {
      for (const l of s.ground) put(l.img, l.x, l.y, l.size, l.rot, 1, l.flat, Math.min(1, (l.life - l.age) / 120) * 0.95);
      for (const p of s.flakes) put(p.img, p.x, p.y, p.size, p.rot, 1, Math.cos(p.flip), 0.95);
      resetTransform();
    },
  };

  // ---------- Halloween: bats, a moon glow, low purple and orange fog, an occasional flicker ----------

  function batSprite(frame) {
    // frame 0: wings up, 1: level, 2: down
    const lift = [-7, 0, 6][frame];
    return sprite(40, 24, (g) => {
      g.translate(20, 12);
      g.fillStyle = '#140a1e';
      // a faint moonlit rim (stroked under each fill), so the dark bats read on a dark sky
      g.strokeStyle = 'rgba(180, 130, 245, 0.8)';
      g.lineWidth = 1.4;
      g.lineJoin = 'round';
      const rimmed = () => { g.stroke(); g.fill(); };
      for (const side of [-1, 1]) {
        g.beginPath();
        g.moveTo(side * 3, -1);
        g.quadraticCurveTo(side * 10, lift - 6, side * 19, lift - 2);
        g.quadraticCurveTo(side * 16, lift + 1, side * 15, lift + 4);
        g.quadraticCurveTo(side * 12, lift + 1, side * 10, lift + 4);
        g.quadraticCurveTo(side * 7, lift + 1, side * 5, lift + 4);
        g.quadraticCurveTo(side * 4, 2, side * 2, 3);
        rimmed();
      }
      g.beginPath();
      g.ellipse(0, 1, 3.4, 5, 0, 0, TAU);
      rimmed();
      g.beginPath(); // ears
      g.moveTo(-2.6, -2.5); g.lineTo(-2, -6.5); g.lineTo(-0.6, -3.6);
      g.moveTo(2.6, -2.5); g.lineTo(2, -6.5); g.lineTo(0.6, -3.6);
      rimmed();
      g.fillStyle = '#ffb347';
      g.fillRect(-1.6, -1.2, 1, 1);
      g.fillRect(0.6, -1.2, 1, 1);
    });
  }
  function moonSprite() {
    return sprite(60, 60, (g) => {
      const grad = g.createRadialGradient(24, 24, 2, 30, 30, 26);
      grad.addColorStop(0, '#fff6d8');
      grad.addColorStop(1, '#f2d28c');
      g.fillStyle = grad;
      g.beginPath();
      g.arc(30, 30, 26, 0, TAU);
      g.fill();
      g.fillStyle = 'rgba(190, 150, 90, 0.35)';
      for (const [x, y, r] of [[22, 22, 5], [38, 33, 7], [27, 41, 3.5], [40, 18, 3]]) { g.beginPath(); g.arc(x, y, r, 0, TAU); g.fill(); }
    });
  }
  // the moon sits in the empty space right of the "Nouvelles" title, with a soft halo
  function drawMoon(moon, t) {
    const mx = anchors.moonX, my = anchors.moonY;
    ctx.globalCompositeOperation = 'lighter';
    put(glow('rgba(255, 200, 120, 0.35)', 90, 0.05), mx, my, 200, 0, 1, 1, 0.8 + 0.1 * Math.sin(t * 0.02));
    ctx.globalCompositeOperation = 'source-over';
    put(moon, mx, my, 46, 0, 1, 1, 0.95);
  }
  // low fog drifting along the bottom of the window
  const makeFog = (imgs) => Array.from({ length: Math.max(6, Math.round(W / 120)) }, (_, i) => ({
    x: (i / Math.max(6, Math.round(W / 120))) * (W + 300) - 150,
    y: H + rand(0, 18),
    w: rand(300, 460),
    h: rand(100, 150),
    img: pick(imgs),
    speed: rand(0.12, 0.3) * (Math.random() < 0.5 ? -1 : 1),
    phase: rand(0, TAU),
  }));
  function stepFog(list, f) {
    for (const fog of list) {
      fog.x += fog.speed * f;
      if (fog.x > W + fog.w / 2) fog.x = -fog.w / 2;
      if (fog.x < -fog.w / 2) fog.x = W + fog.w / 2;
    }
  }
  function drawFog(list, t, alpha) {
    for (const fog of list) put(fog.img, fog.x, fog.y + Math.sin(t * 0.006 + fog.phase) * 6, fog.w, 0, 1, fog.h / fog.w, alpha);
  }
  const halloween = {
    init(s) {
      s.flakes = []; // embers rising from the fog
      s.bats = [];
      s.frames = [0, 1, 2].map(batSprite);
      s.moon = moonSprite();
      s.fogImgs = ['rgba(150, 80, 220, 0.6)', 'rgba(255, 130, 40, 0.4)', 'rgba(120, 70, 190, 0.55)'].map((c) => glow(c, 120, 0.25));
      s.flash = 0;
      s.nextFlash = rand(400, 900);
      s.nextBat = 0;
    },
    layout(s) {
      s.fog = makeFog(s.fogImgs);
    },
    count: () => Math.round(18 * density),
    spawn: (s, y) => ({ x: rand(0, W), y: y ?? H + rand(0, 10), vy: -rand(0.2, 0.5), r: rand(0.8, 1.6), tw: rand(0, TAU), life: rand(0.5, 0.9) }),
    step(s, f, t) {
      if ((s.nextBat -= f) < 0 && s.bats.length < 2 + Math.round(density * 2)) {
        const left = Math.random() < 0.5;
        s.bats.push({ x: left ? -30 : W + 30, y: rand(70, H * 0.55), dir: left ? 1 : -1, speed: rand(1.1, 2.2), size: rand(30, 50), phase: rand(0, TAU), flap: rand(0.22, 0.32), bob: rand(0.02, 0.04) });
        s.nextBat = rand(50, 160) / density;
      }
      for (let i = s.bats.length - 1; i >= 0; i--) {
        const b = s.bats[i];
        b.x += b.dir * b.speed * f;
        b.phase += f;
        if (b.x < -60 || b.x > W + 60) s.bats.splice(i, 1);
      }
      stepFog(s.fog, f);
      for (const p of s.flakes) {
        p.y += p.vy * f;
        p.x += Math.sin((p.tw += 0.04 * f)) * 0.25 * f;
        if (p.y < H * 0.55) Object.assign(p, this.spawn(s));
      }
      if (!reduce && (s.nextFlash -= f) < 0) { s.flash = 26; s.nextFlash = rand(600, 1300); }
      if (s.flash > 0) s.flash -= f;
    },
    draw(s) {
      for (const b of s.bats) {
        const k = Math.sin(b.phase * b.flap);
        const frame = k > 0.4 ? 0 : k < -0.4 ? 2 : 1;
        put(glow('rgba(170, 110, 255, 0.5)', 20, 0.1), b.x, b.y + Math.sin(b.phase * b.bob) * 14, b.size * 1.3, 0, 1, 0.6, 0.35);
        put(s.frames[frame], b.x, b.y + Math.sin(b.phase * b.bob) * 14, b.size, Math.sin(b.phase * b.bob) * 0.15, b.dir, 1, 0.95);
      }
      resetTransform();
    },
    soft(s, t) {
      // the moon sits in the empty space right of the "Nouvelles" title, with a soft halo
      drawMoon(s.moon, t);
      drawFog(s.fog, t, 0.8);
      ctx.globalCompositeOperation = 'lighter';
      for (const p of s.flakes) {
        const a = Math.max(0, Math.min(1, (p.y - H * 0.55) / (H * 0.2))) * p.life * (0.6 + 0.4 * Math.sin(p.tw * 3));
        put(glow('rgba(255, 150, 50, 1)', 5, 0.3), p.x, p.y, p.r * 4, 0, 1, 1, a);
      }
      ctx.globalCompositeOperation = 'source-over';
      resetTransform();
      if (s.flash > 0) {
        // two quick pale flashes, like a light flickering
        const on = s.flash > 20 || (s.flash > 8 && s.flash < 13);
        if (on) { ctx.fillStyle = 'rgba(200, 170, 255, 0.07)'; ctx.fillRect(0, 0, W, H); }
      }
    },
  };

  // ---------- Custom themes (made on the admin website, design/THEMES-V2.md) ----------
  // Layers drawn in order (first = back) with the built-ins' sprites and overlays, parameterised. Solid particles
  // are erased over the buttons and cards like the built-ins' leaves and petals; glows, fog, the sun and the moon
  // pass over them. The aurora is the winter one (behind everything, CSS), with the theme's colours.

  const hexRgb = (hex) => [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16));
  const rgba = (hex, a) => `rgba(${hexRgb(hex).join(', ')}, ${a})`;
  // hex mixed towards `target` (0..1)
  const mix = (hex, target, k) => {
    const b = hexRgb(target);
    return `#${hexRgb(hex).map((c, i) => Math.round(c + (b[i] - c) * k).toString(16).padStart(2, '0')).join('')}`;
  };

  // speed: the kind's natural speed (speed 1), in window pixels per frame. soft: glows drawn with 'lighter'.
  const KINDS = {
    snow: { speed: 0.6, colors: ['#f0f8ff'] },
    petals: { speed: 0.6, colors: PETALS, sprites: (c) => [petalSprite(c, mix(c, '#d0306a', 0.35))], flip: 'x' },
    leaves: { speed: 0.8, colors: ['#e8762b', '#d2402e', '#9a6230', '#e6a634', '#f08d3c'], sprites: (c) => [leafSprite(c, mix(c, '#000000', 0.32))], flip: 'y' },
    confetti: { speed: 0.5, colors: PASTELS, sprites: confettiSprites, flip: 'y' },
    eggs: { speed: 0.5, colors: EGGS.map((e) => e[0]) },
    stars: { speed: 0.4, colors: ['#ffe08a'], sprites: (c) => [starSprite(c)] },
    sparkles: { speed: 0.3, colors: ['#fffae1'], soft: true },
    fireflies: { speed: 0.3, colors: ['#ffdc6e'], soft: true },
    bats: { speed: 1.6, colors: [] },
    embers: { speed: 0.35, colors: ['#ff9632'], soft: true },
    image: { speed: 0.6, colors: [] },
  };

  // Images (« theme-assets/<sha256>.png »): downloaded and checked by the main process, drawn once on a canvas.
  const images = new Map(); // path -> Promise<sprite | null>
  function loadImage(path) {
    if (!images.has(path)) {
      images.set(path, Promise.resolve(window.launcher?.themeImage?.(path))
        .then((url) => url && new Promise((resolve) => {
          const img = new Image();
          img.onload = () => {
            const k = 96 / Math.max(img.naturalWidth, img.naturalHeight, 1);
            resolve(sprite(Math.max(1, img.naturalWidth * k), Math.max(1, img.naturalHeight * k), (g, w, h) => g.drawImage(img, 0, 0, w, h)));
          };
          img.onerror = () => resolve(null);
          img.src = url;
        }))
        .catch(() => null)
        .then((result) => {
          if (!result) images.delete(path); // tried again at the next pack refresh that restarts the theme
          return result || null;
        }));
    }
    return images.get(path);
  }

  // Net drift of a layer (without sway), in window pixels per frame.
  function drift(L, v) {
    const wind = L.wind * 1.2;
    switch (L.direction) {
      case 'up': return [wind, -v];
      case 'left': return [wind - v, 0];
      case 'right': return [wind + v, 0];
      case 'float': return [wind, 0];
      default: return [wind, v];
    }
  }

  function particle(layer, anywhere) {
    const L = layer.def;
    const p = {
      x: 0, y: 0,
      size: rand(L.size[0], L.size[1]),
      v: rand(0.7, 1.3),
      c: Math.floor(Math.random() * Math.max(1, layer.imgs.length || layer.colors.length)),
      rot: L.spin ? rand(0, TAU) : rand(-0.25, 0.25),
      vr: rand(-0.04, 0.04),
      flip: rand(0, TAU),
      vf: rand(0.03, 0.07),
      ph: rand(0, TAU),
      tw: rand(0, TAU),
      wander: rand(0, TAU),
      age: rand(0, 1000),
    };
    if (anywhere || L.direction === 'float') { p.x = rand(0, W); p.y = rand(0, H); return p; }
    // come in from the side the layer moves away from
    const [vx, vy] = drift(L, KINDS[L.kind].speed * L.speed * p.v);
    const ax = Math.abs(vx), ay = Math.abs(vy), m = p.size + 10;
    if (ax + ay < 1e-6) { p.x = rand(0, W); p.y = rand(0, H); }
    else if (Math.random() < ay / (ax + ay)) { p.x = rand(0, W); p.y = vy > 0 ? -m : H + m; }
    else { p.x = vx > 0 ? -m : W + m; p.y = rand(0, H); }
    return p;
  }

  // Window-size scaling of `count`: exact in the default 1000 x 620 window.
  const areaScale = () => Math.min(1.8, Math.max(0.75, (W * H) / (1000 * 620)));

  function particleLayer(L, s) {
    const kind = KINDS[L.kind];
    const colors = L.colors.length ? L.colors : kind.colors;
    const layer = { def: L, kind, colors, imgs: [], list: [], soft: Boolean(kind.soft) };
    if (kind.sprites) layer.imgs = colors.flatMap((c) => kind.sprites(c));
    else if (L.kind === 'eggs') {
      layer.imgs = L.colors.length
        ? colors.map((c, i) => eggSprite(c, colors.length > 1 ? colors[(i + 1) % colors.length] : mix(c, '#000000', 0.3), '#ffffff'))
        : EGGS.map((e) => eggSprite(...e));
    } else if (L.kind === 'bats') layer.imgs = [0, 1, 2].map(batSprite);
    else if (L.kind === 'image') {
      layer.waiting = true;
      loadImage(L.image).then((img) => {
        if (scene !== s) return;
        layer.waiting = false;
        if (img) { layer.imgs = [img]; fillLayer(layer); } // a failed image: the layer is skipped
      });
    }
    return layer;
  }
  function fillLayer(layer) {
    if (layer.waiting || (layer.def.kind === 'image' && !layer.imgs.length)) { layer.list.length = 0; return; }
    const want = Math.round(layer.def.count * areaScale() * (reduce ? 0.5 : 1));
    while (layer.list.length > want) layer.list.pop();
    while (layer.list.length < want) layer.list.push(particle(layer, true));
  }

  function stepParticles(layer, f) {
    const L = layer.def, flying = L.kind === 'bats';
    const horizontal = L.direction === 'left' || L.direction === 'right';
    for (const p of layer.list) {
      const v = layer.kind.speed * L.speed * p.v;
      let [vx, vy] = drift(L, v);
      if (L.direction === 'float') {
        p.wander += rand(-0.08, 0.08) * f;
        vx += Math.cos(p.wander) * v;
        vy += Math.sin(p.wander) * v;
      }
      p.ph += 0.02 * f;
      const sway = Math.sin(p.ph) * L.sway * 0.9;
      p.x += (vx + (horizontal ? 0 : sway)) * f;
      p.y += (vy + (horizontal ? sway : 0)) * f;
      if (L.spin && !flying) { p.rot += p.vr * f; p.flip += p.vf * f; }
      p.tw += 0.06 * f;
      p.age += f;
      p.dir = vx < -0.01 ? -1 : vx > 0.01 ? 1 : p.dir || 1;
      const m = p.size + 20;
      if (p.x < -m || p.x > W + m || p.y < -m || p.y > H + m) {
        if (L.direction === 'float') {
          // drifts around: comes back on the other side
          if (p.x < -m) p.x = W + m - 1; else if (p.x > W + m) p.x = -m + 1;
          if (p.y < -m) p.y = H + m - 1; else if (p.y > H + m) p.y = -m + 1;
        } else Object.assign(p, particle(layer, false));
      }
    }
  }

  function drawParticles(layer) {
    const L = layer.def, alpha = L.opacity;
    if (L.kind === 'snow') {
      layer.colors.forEach((c, i) => {
        ctx.fillStyle = rgba(c, 0.8 * alpha);
        ctx.beginPath();
        for (const p of layer.list) if (p.c % layer.colors.length === i) { const r = p.size / 2; ctx.moveTo(p.x + r, p.y); ctx.arc(p.x, p.y, r, 0, TAU); }
        ctx.fill();
      });
      return;
    }
    for (const p of layer.list) {
      const img = layer.imgs[p.c % layer.imgs.length];
      if (!img) continue;
      if (L.kind === 'bats') {
        const k = Math.sin(p.age * 0.27);
        const bob = Math.sin(p.age * 0.03) * 10;
        put(glow('rgba(170, 110, 255, 0.5)', 20, 0.1), p.x, p.y + bob, p.size * 1.3, 0, 1, 0.6, 0.35 * alpha);
        put(layer.imgs[k > 0.4 ? 0 : k < -0.4 ? 2 : 1], p.x, p.y + bob, p.size, Math.sin(p.age * 0.03) * 0.15, p.dir, 1, 0.95 * alpha);
      } else if (L.kind === 'stars') {
        const a = 0.55 + 0.45 * Math.sin(p.tw * 0.5);
        put(img, p.x, p.y, p.size * (0.8 + 0.2 * a), p.rot, 1, 1, a * alpha);
      } else {
        const flip = L.spin ? layer.kind.flip : null;
        const sx = flip === 'x' ? Math.cos(p.flip) * 0.8 + 0.2 * Math.sign(Math.cos(p.flip) || 1) : 1;
        const sy = flip === 'y' ? Math.cos(p.flip) : 1;
        put(img, p.x, p.y, p.size, p.rot, sx, sy, alpha);
      }
    }
  }

  function softParticles(layer) {
    const L = layer.def, alpha = L.opacity;
    for (const p of layer.list) {
      const c = layer.colors[p.c % layer.colors.length];
      const a = 0.35 + 0.65 * (0.5 + 0.5 * Math.sin(p.tw));
      if (L.kind === 'stars') put(glow(rgba(c, 0.9), 20, 0.02), p.x, p.y, p.size * 2.6, 0, 1, 1, (0.55 + 0.45 * Math.sin(p.tw * 0.5)) * 0.5 * alpha);
      else if (L.kind === 'fireflies') {
        put(glow(rgba(c, 0.9), 10, 0.1), p.x, p.y, p.size * 3.75, 0, 1, 1, a * 0.7 * alpha);
        put(glow(rgba(mix(c, '#ffffff', 0.8), 1), 4, 0.5), p.x, p.y, p.size, 0, 1, 1, a * alpha);
      } else if (L.kind === 'sparkles') put(glow(rgba(c, 1), 4, 0.5), p.x, p.y, p.size, 0, 1, 1, a * alpha);
      else if (L.kind === 'embers') put(glow(rgba(c, 1), 5, 0.3), p.x, p.y, p.size, 0, 1, 1, (0.6 + 0.4 * Math.sin(p.tw * 2)) * alpha);
    }
  }

  // Each layer: { draw (solid, erased over the UI), soft (over the UI), step, layout, fill }
  function makeLayer(L, s) {
    switch (L.type) {
      case 'particles': {
        const layer = particleLayer(L, s);
        return {
          fill: () => fillLayer(layer),
          step: (f) => stepParticles(layer, f),
          draw: layer.soft ? null : () => drawParticles(layer),
          soft: layer.soft || L.kind === 'stars' ? () => softParticles(layer) : null,
          additive: true,
        };
      }
      case 'garland': {
        const g = { bulbColors: L.colors.length ? L.colors : BULB_COLORS };
        g.bulbs = g.bulbColors.map(bulbSprite);
        return { layout: () => layoutGarland(g), draw: (t) => drawGarland(g, t), soft: (t) => softGarland(g, t), additive: true };
      }
      case 'fog': {
        const c = L.color;
        const imgs = [rgba(c, 0.6), rgba(mix(c, '#ffffff', 0.25), 0.45), rgba(mix(c, '#000000', 0.2), 0.55)].map((x) => glow(x, 120, 0.25));
        const g = { list: [] };
        return {
          layout: () => (g.list = makeFog(imgs)),
          step: (f) => stepFog(g.list, f),
          soft: (t) => drawFog(g.list, t, Math.min(1, L.opacity * 2)),
        };
      }
      case 'glow': {
        const c = L.color;
        const ray = L.rays ? raySprite(hexRgb(mix(c, '#ffffff', 0.5)).join(', ')) : null;
        const rays = L.rays ? makeRays() : null;
        const side = L.corner === 'top-left' ? -1 : 1;
        return { soft: (t) => drawSun(t, side, rgba(c, 0.5), rgba(mix(c, '#ffffff', 0.75), 0.9), ray, rays), additive: true };
      }
      case 'moon': {
        const moon = moonSprite();
        return { soft: (t) => drawMoon(moon, t) };
      }
      default:
        return {}; // aurora: CSS (see configure)
    }
  }

  const custom = {
    init(s) {
      s.flakes = [];
      s.layers = s.def.layers.map((L) => makeLayer(L, s));
    },
    layout(s) {
      for (const l of s.layers) l.layout?.();
      custom.fill(s);
    },
    fill(s) {
      for (const l of s.layers) l.fill?.();
    },
    step(s, f) {
      for (const l of s.layers) l.step?.(f);
    },
    draw(s, t) {
      for (const l of s.layers) if (l.draw) { l.draw(t); resetTransform(); }
    },
    soft(s, t) {
      for (const l of s.layers) {
        if (!l.soft) continue;
        ctx.globalCompositeOperation = l.additive ? 'lighter' : 'source-over';
        l.soft(t);
        ctx.globalCompositeOperation = 'source-over';
        resetTransform();
      }
    },
  };

  // Accent (JOUER, progress bar), background tint and aurora colours of a custom theme, as CSS variables.
  function applyCustomStyle(def) {
    const body = document.body;
    const css = body.style;
    const accent = def?.accent, tint = def?.tint;
    const aurora = def?.layers.find((l) => l.type === 'aurora');
    body.classList.toggle('custom-accent', Boolean(accent));
    body.classList.toggle('custom-tint', Boolean(tint));
    body.classList.toggle('custom-aurora', Boolean(aurora));
    if (accent) {
      const [r, g, b] = hexRgb(accent);
      css.setProperty('--ct-accent', accent);
      css.setProperty('--ct-accent-dark', mix(accent, '#000000', 0.28));
      css.setProperty('--ct-accent-rgb', `${r}, ${g}, ${b}`);
      css.setProperty('--ct-on-accent', 0.299 * r + 0.587 * g + 0.114 * b > 165 ? '#1a1206' : '#ffffff');
    }
    if (tint) {
      const k = def.tintStrength;
      css.setProperty('--ct-tint-rgb', hexRgb(tint).join(', '));
      css.setProperty('--ct-tint-a', String(k));
      css.setProperty('--ct-tint-b', String(+(k * 0.7).toFixed(3)));
      css.setProperty('--ct-bg', mix('#0f1117', tint, k * 0.12));
    }
    const auroraColors = aurora && aurora.colors.length ? aurora.colors : [];
    for (let i = 0; i < 3; i++) {
      if (auroraColors.length) css.setProperty(`--aurora-${i + 1}`, auroraColors[i % auroraColors.length]);
      else css.removeProperty(`--aurora-${i + 1}`);
    }
  }

  const SEASONS = { christmas, easter, spring, summer, fall, halloween, custom };

  // ---------- Layout ----------

  function textRect(el) {
    const range = document.createRange();
    range.selectNodeContents(el);
    return range.getBoundingClientRect();
  }
  // Black where nothing may be drawn, with soft edges: erased from each frame (destination-out), so a particle
  // fades out in front of the logo and the title instead of being cut by a hard box.
  let mask = null, uiMask = null, maskKey = '';
  function buildMask(canvas, rects) {
    canvas = canvas || document.createElement('canvas');
    canvas.width = Math.round(W * dpr);
    canvas.height = Math.round(H * dpr);
    const g = canvas.getContext('2d');
    g.setTransform(dpr, 0, 0, dpr, 0, 0);
    g.clearRect(0, 0, W, H);
    g.filter = 'blur(6px)';
    g.fillStyle = '#000';
    for (const r of rects) {
      g.beginPath();
      g.roundRect(r.x, r.y, r.w, r.h, 10);
      g.fill();
    }
    return canvas;
  }
  const overlaps = (a, b) => a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h;
  // Interactive UI and text the solid shapes must not cover (the canvas sits above the page so winter can frost it).
  const UI = '.window-buttons, .update-banner, .live-band, .maintenance, .chips, .server-line, .online-players, .install-panel, .news-card, .bottombar .account, .progress-area, .icon-button, .play-group, .play-menu, .offline-notice';
  function eraseWith(m) {
    ctx.globalCompositeOperation = 'destination-out';
    ctx.globalAlpha = 1;
    ctx.setTransform(1, 0, 0, 1, 0, 0);
    ctx.drawImage(m, 0, 0);
    ctx.globalCompositeOperation = 'source-over';
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
  }
  function measure() {
    const rects = [];
    const pad = 8;
    const add = (r) => r && r.width > 0 && rects.push({ x: r.left - pad, y: r.top - pad, w: r.width + pad * 2, h: r.height + pad * 2 });
    for (const el of document.querySelectorAll('.hero-logo, .titlebar .brand img')) add(el.getBoundingClientRect());
    for (const el of document.querySelectorAll('#pack-name, .titlebar .brand > span:first-of-type')) add(textRect(el));
    const ui = [];
    const heading = document.querySelector('.news h2');
    for (const el of [...document.querySelectorAll(UI), ...(heading ? [heading] : [])]) {
      const r = el === heading ? textRect(el) : el.getBoundingClientRect();
      if (r.width > 0 && r.height > 0) ui.push({ x: r.left - 6, y: r.top - 6, w: r.width + 12, h: r.height + 12 });
    }
    const keyOf = (list) => list.map((r) => [r.x, r.y, r.w, r.h].map(Math.round).join(',')).join('|');
    const key = `${keyOf(rects)}#${keyOf(ui)}|${W}x${H}x${dpr}`;
    let changed = false;
    if (key !== maskKey) {
      changed = maskKey !== '';
      maskKey = key;
      excluded = rects;
      uiRects = ui;
      mask = buildMask(mask, excluded);
      uiMask = buildMask(uiMask, uiRects);
    }
    const brand = document.querySelector('.titlebar .brand')?.getBoundingClientRect();
    const controls = document.querySelector('.titlebar .window-buttons')?.getBoundingClientRect();
    const news = document.querySelector('#news-section h2')?.getBoundingClientRect();
    const newsVisible = news && news.width > 0;
    const old = anchors.brandRight;
    anchors = {
      brandRight: brand ? Math.min(W * 0.6, brand.right) : 220,
      controlsLeft: controls && controls.width > 0 ? controls.left : W - 140,
      barTop: Math.min(H - 30, document.querySelector('.bottombar')?.getBoundingClientRect().top || H - 90),
      moonX: newsVisible ? Math.min(W - 50, document.querySelector('#news-section').getBoundingClientRect().right - 70) : W - 110,
      moonY: newsVisible ? news.top + news.height / 2 - 4 : 90,
    };
    if (scene && (changed || (old !== undefined && Math.abs(old - anchors.brandRight) > 2))) SEASONS[theme].layout?.(scene);
  }
  function resize() {
    dpr = window.devicePixelRatio || 1;
    W = innerWidth;
    H = innerHeight;
    canvas.width = Math.round(W * dpr);
    canvas.height = Math.round(H * dpr);
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    if (!scene) return;
    measure();
    SEASONS[theme].layout?.(scene);
  }

  // ---------- Loop ----------

  function fill() {
    const def = SEASONS[theme];
    if (def.fill) return def.fill(scene);
    const want = def.count() * (reduce ? 0.5 : 1);
    while (scene.flakes.length > want) scene.flakes.pop();
    while (scene.flakes.length < want) scene.flakes.push(def.spawn(scene, rand(0, H)));
  }

  let t = 0, last = 0, lastMeasure = 0;
  function loop(now) {
    if (!running) return;
    requestAnimationFrame(loop);
    if (paused || document.hidden) { last = now; return; }
    const started = performance.now();
    // in window pixels per 60 fps frame, whatever the screen's refresh rate; very slow with reduced motion
    const f = Math.min(3, (now - (last || now)) / 16.67 || 1) * (reduce ? 0.2 : 1);
    last = now;
    t += f;
    if (now - lastMeasure > 500) { lastMeasure = now; measure(); }
    const def = SEASONS[theme];
    def.step(scene, f, t);
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, W, H);
    def.draw(scene, t); // solid shapes, then erased over buttons, cards and text
    if (uiRects.length) eraseWith(uiMask);
    def.soft?.(scene, t); // glows, light and fog may pass over the UI
    // never over the logo or the title
    if (excluded.length) eraseWith(mask);
    perf.frames += 1;
    perf.ms += performance.now() - started;
  }

  function start(key, def = null) {
    const sig = def ? JSON.stringify(def) : '';
    if (theme === key && running && scene?.sig === sig) return;
    theme = key;
    scene = { def, sig };
    SEASONS[key].init(scene);
    canvas.hidden = false;
    resize();
    measure();
    SEASONS[key].layout?.(scene);
    fill();
    if (!running) {
      running = true;
      last = 0;
      requestAnimationFrame(loop);
    }
  }
  function stop() {
    running = false;
    theme = null;
    scene = null;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, W, H);
  }

  addEventListener('resize', () => scene && resize());

  window.themes = {
    /** { theme: null | a built-in key | a custom theme id, custom: the custom theme (themesCore) when it is one } */
    configure({ theme: key = null, custom: def = null } = {}) {
      const isCustom = Boolean(key && def && def.id === key);
      const season = isCustom ? 'custom' : key !== 'custom' && SEASONS[key] ? key : null;
      // winter first: when it turns off, it hides and clears the shared canvas
      window.winter.configure({ style: key === 'winter' ? 'winter' : 'base' });
      const body = document.body.classList;
      // (not « theme-custom »: that class is the palette's « Couleur personnalisée » in style.css)
      for (const name of Object.keys(SEASONS)) if (name !== 'custom') body.toggle(`theme-${name}`, name === season);
      body.toggle('custom-theme', isCustom);
      body.toggle('special-theme', Boolean(season || key === 'winter'));
      applyCustomStyle(isCustom ? def : null);
      customId = isCustom ? key : null;
      if (season) {
        start(season, isCustom ? def : null);
        fill();
        canvas.hidden = false; // winter.js hides it each time it is told to stay off
      } else if (running) {
        stop();
        if (key !== 'winter') canvas.hidden = true;
      }
    },
    /** Paused while the game runs: no CPU taken from Minecraft. */
    pause(value) {
      paused = Boolean(value);
      window.winter.pause(value);
    },
    active: () => customId || theme || (document.body.classList.contains('winter') ? 'winter' : null),
    /** Development: average time of one frame (step + drawing commands), in milliseconds. */
    __perf: () => ({ theme: customId || theme, frames: perf.frames, avgMs: perf.frames ? +(perf.ms / perf.frames).toFixed(3) : 0 }),
  };
})();
