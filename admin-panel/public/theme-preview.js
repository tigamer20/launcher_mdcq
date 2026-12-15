// Live preview of a custom theme in the admin site's theme editor (design/THEMES-V2.md). Draws the layers of a
// theme ({ accent, tint, tintStrength, layers }) on a small mock of the launcher. Approximate on purpose: the
// launchers have their own renderer, this only needs to be recognisable with the same parameters.
// Exposes window.ThemePreview = { create(canvas, getTheme) -> { start(), stop() } }.
(function () {
  'use strict';

  const REF_WIDTH = 1280; // launcher window width the parameters are meant for
  const TAU = Math.PI * 2;

  // Natural speed (px/s at REF_WIDTH) and own colours of each particle kind.
  const KINDS = {
    snow: { speed: 45, colors: ['#ffffff', '#eaf4ff'] },
    petals: { speed: 50, colors: ['#ffc6d9', '#ffd9e6', '#f9a9c6', '#ffe8ef'] },
    leaves: { speed: 60, colors: ['#e8762b', '#d2402e', '#9a6230', '#e6a634', '#f08d3c'] },
    confetti: { speed: 80, colors: ['#ff4d5e', '#3ddc84', '#ffd24d', '#5ab4ff', '#ff8a3d', '#c58bff'] },
    eggs: { speed: 40, colors: ['#ffc4d6', '#c3f0d6', '#fff1a8', '#cbd6ff', '#e6cdff', '#ffd9b8'] },
    stars: { speed: 18, colors: ['#ffd26e'] },
    sparkles: { speed: 14, colors: ['#ffffff', '#fff3b0'] },
    fireflies: { speed: 16, colors: ['#ffdc6e'] },
    bats: { speed: 70, colors: ['#1a0f26'] },
    embers: { speed: 40, colors: ['#ff9632', '#ffb347'] },
    image: { speed: 50, colors: ['#ffffff'] },
  };
  const DIRS = { down: [0, 1], up: [0, -1], left: [-1, 0], right: [1, 0] };
  const GARLAND = ['#ff4d5e', '#3ddc84', '#ffd24d', '#5ab4ff', '#ff8a3d'];
  const AURORA = ['#3ddc84', '#7cc4ff', '#a98bff'];

  const rand = (a, b) => a + Math.random() * (b - a);
  const pick = (list) => list[Math.floor(Math.random() * list.length)];
  function rgba(hex, alpha) {
    const n = parseInt(String(hex || '#ffffff').slice(1), 16);
    return `rgba(${(n >> 16) & 255}, ${(n >> 8) & 255}, ${n & 255}, ${alpha})`;
  }

  const images = new Map(); // path -> HTMLImageElement
  function image(path) {
    if (!images.has(path)) {
      const img = new Image();
      img.src = `/${path}`;
      images.set(path, img);
    }
    const img = images.get(path);
    return img.complete && img.naturalWidth ? img : null;
  }

  function create(canvas, getTheme) {
    const ctx = canvas.getContext('2d');
    const sims = new WeakMap(); // layer object -> { particles }
    const reduce = window.matchMedia('(prefers-reduced-motion: reduce)');
    let frame = 0;
    let last = 0;
    let t = 0;
    let W = 640;
    let H = 400;

    function resize() {
      const ratio = Math.min(2, window.devicePixelRatio || 1);
      const width = canvas.clientWidth || 640;
      W = width;
      H = Math.round(width * 0.625);
      if (canvas.width !== Math.round(W * ratio)) {
        canvas.width = Math.round(W * ratio);
        canvas.height = Math.round(H * ratio);
      }
      ctx.setTransform(ratio, 0, 0, ratio, 0, 0);
    }

    function spawn(layer, scale, anywhere) {
      const [min, max] = layer.size || [6, 12];
      // The preview is much smaller than a launcher window: sizes and counts shrink less than the width so it stays
      // readable (approximate on purpose).
      const p = {
        size: rand(min, max) * Math.sqrt(scale),
        jitter: rand(0.6, 1.4),
        phase: rand(0, TAU),
        swayFreq: rand(0.6, 1.4),
        rot: rand(0, TAU),
        vr: rand(-2, 2),
        color: null,
        heading: rand(0, TAU),
        twinkle: rand(0, TAU),
      };
      const own = layer.colors && layer.colors.length ? layer.colors : KINDS[layer.kind].colors;
      p.color = pick(own);
      p.color2 = pick(own);
      const m = p.size * 2 + 20;
      const dir = layer.direction || 'down';
      if (anywhere || dir === 'float') {
        p.x = rand(0, W);
        p.y = rand(0, H);
      } else if (dir === 'down') {
        p.x = rand(-W * 0.2, W * 1.2);
        p.y = -m;
      } else if (dir === 'up') {
        p.x = rand(-W * 0.2, W * 1.2);
        p.y = H + m;
      } else if (dir === 'left') {
        p.x = W + m;
        p.y = rand(0, H);
      } else {
        p.x = -m;
        p.y = rand(0, H);
      }
      return p;
    }

    function stepParticles(layer, dt, scale) {
      let sim = sims.get(layer);
      if (!sim) {
        sim = { particles: [], key: '' };
        sims.set(layer, sim);
      }
      // Size or colour changed: new particles (so the preview reacts right away).
      const key = JSON.stringify([layer.kind, layer.size, layer.colors, layer.direction, W]);
      if (sim.key !== key) {
        sim.key = key;
        sim.particles = [];
      }
      const want = Math.round((layer.count || 0) * scale ** 1.5);
      while (sim.particles.length < want) sim.particles.push(spawn(layer, scale, true));
      sim.particles.length = Math.min(sim.particles.length, want);

      const kind = KINDS[layer.kind] || KINDS.snow;
      const speed = kind.speed * (layer.speed ?? 1) * scale;
      const wind = (layer.wind || 0) * 70 * scale;
      const sway = (layer.sway || 0) * 22 * scale;
      const dir = layer.direction || 'down';
      const img = layer.kind === 'image' && layer.image ? image(layer.image) : null;
      ctx.save();
      ctx.globalAlpha = layer.opacity ?? 1;
      for (const p of sim.particles) {
        let vx;
        let vy;
        if (dir === 'float') {
          p.heading += rand(-0.6, 0.6) * dt;
          vx = Math.cos(p.heading) * speed * 0.5 * p.jitter + wind;
          vy = Math.sin(p.heading) * speed * 0.5 * p.jitter;
        } else {
          const [dx, dy] = DIRS[dir];
          vx = dx * speed * p.jitter + wind;
          vy = dy * speed * p.jitter;
        }
        p.x += vx * dt;
        p.y += vy * dt;
        p.phase += dt * p.swayFreq * 1.6;
        if (layer.spin) p.rot += p.vr * dt;
        p.twinkle += dt * 3;
        const m = p.size * 2 + 20;
        const out = p.y > H + m || p.y < -m - 1 || p.x > W + m || p.x < -m - 1;
        if (out) {
          if (dir === 'float') {
            p.x = (p.x + W + 2 * m) % (W + 2 * m) - m;
            p.y = (p.y + H + 2 * m) % (H + 2 * m) - m;
          } else {
            Object.assign(p, spawn(layer, scale, false));
          }
        }
        // sway: sideways to the motion
        const off = Math.sin(p.phase) * sway;
        const horizontal = dir === 'left' || dir === 'right';
        const x = p.x + (horizontal ? 0 : off);
        const y = p.y + (horizontal ? off : 0);
        drawParticle(layer.kind, p, x, y, img, layer.spin);
      }
      ctx.restore();
    }

    function star(points, outer, inner) {
      ctx.beginPath();
      for (let i = 0; i < points * 2; i++) {
        const r = i % 2 ? inner : outer;
        const a = (i * Math.PI) / points - Math.PI / 2;
        ctx.lineTo(Math.cos(a) * r, Math.sin(a) * r);
      }
      ctx.closePath();
    }

    function glowDot(x, y, r, color, alpha) {
      const g = ctx.createRadialGradient(x, y, 0, x, y, r);
      g.addColorStop(0, rgba(color, alpha));
      g.addColorStop(1, rgba(color, 0));
      ctx.fillStyle = g;
      ctx.fillRect(x - r, y - r, r * 2, r * 2);
    }

    function drawParticle(kind, p, x, y, img, spin) {
      const s = p.size;
      const base = ctx.globalAlpha;
      ctx.save();
      ctx.translate(x, y);
      ctx.rotate(p.rot + (spin ? 0 : Math.sin(p.phase) * 0.25));
      switch (kind) {
        case 'snow':
          ctx.fillStyle = p.color;
          ctx.beginPath();
          ctx.arc(0, 0, s / 2, 0, TAU);
          ctx.fill();
          break;
        case 'petals':
          ctx.fillStyle = p.color;
          ctx.beginPath();
          ctx.ellipse(0, 0, s / 2, s / 3.4, 0, 0, TAU);
          ctx.fill();
          ctx.fillStyle = 'rgba(240, 139, 176, 0.45)';
          ctx.beginPath();
          ctx.ellipse(s / 6, 0, s / 5, s / 7, 0, 0, TAU);
          ctx.fill();
          break;
        case 'leaves':
          ctx.fillStyle = p.color;
          ctx.beginPath();
          ctx.moveTo(0, -s / 2);
          ctx.quadraticCurveTo(s / 2, -s / 8, 0, s / 2);
          ctx.quadraticCurveTo(-s / 2, -s / 8, 0, -s / 2);
          ctx.fill();
          ctx.strokeStyle = 'rgba(60, 30, 10, 0.55)';
          ctx.lineWidth = Math.max(1, s / 14);
          ctx.beginPath();
          ctx.moveTo(0, -s / 2.4);
          ctx.lineTo(0, s / 1.6);
          ctx.stroke();
          break;
        case 'confetti':
          ctx.scale(1, spin ? Math.cos(p.phase * 2) : 1);
          ctx.fillStyle = p.color;
          ctx.fillRect(-s / 2, -s / 4.5, s, s / 2.25);
          break;
        case 'eggs': {
          ctx.fillStyle = p.color;
          ctx.beginPath();
          ctx.ellipse(0, 0, s * 0.38, s / 2, 0, 0, TAU);
          ctx.fill();
          ctx.save();
          ctx.clip();
          ctx.fillStyle = p.color2 === p.color ? '#ffffff' : p.color2;
          ctx.fillRect(-s / 2, -s / 12, s, s / 6);
          ctx.fillStyle = 'rgba(255,255,255,0.55)';
          ctx.fillRect(-s / 2, s / 6, s, s / 14);
          ctx.restore();
          break;
        }
        case 'stars':
          ctx.globalAlpha = base * (0.65 + 0.35 * Math.sin(p.twinkle));
          glowDot(0, 0, s * 1.3, p.color, 0.35);
          ctx.fillStyle = p.color;
          star(5, s / 2, s / 4.6);
          ctx.fill();
          break;
        case 'sparkles':
          ctx.globalAlpha = base * Math.max(0, Math.sin(p.twinkle));
          glowDot(0, 0, s, p.color, 0.4);
          ctx.fillStyle = p.color;
          star(4, s / 2, s / 9);
          ctx.fill();
          break;
        case 'fireflies':
          ctx.globalAlpha = base * (0.35 + 0.65 * Math.abs(Math.sin(p.twinkle * 0.6)));
          glowDot(0, 0, s * 1.6, p.color, 0.7);
          ctx.fillStyle = '#fffbe6';
          ctx.beginPath();
          ctx.arc(0, 0, s / 6, 0, TAU);
          ctx.fill();
          break;
        case 'bats': {
          const flap = Math.sin(p.phase * 6) * s * 0.28;
          ctx.rotate(-(p.rot + (spin ? 0 : Math.sin(p.phase) * 0.25)));
          ctx.fillStyle = p.color;
          ctx.strokeStyle = 'rgba(180, 130, 245, 0.7)';
          ctx.lineWidth = 1;
          ctx.beginPath();
          ctx.moveTo(0, -s * 0.1);
          ctx.quadraticCurveTo(-s * 0.3, -s * 0.3 - flap, -s * 0.55, -s * 0.05 - flap);
          ctx.quadraticCurveTo(-s * 0.35, s * 0.02, -s * 0.2, s * 0.15);
          ctx.quadraticCurveTo(-s * 0.08, s * 0.05, 0, s * 0.2);
          ctx.quadraticCurveTo(s * 0.08, s * 0.05, s * 0.2, s * 0.15);
          ctx.quadraticCurveTo(s * 0.35, s * 0.02, s * 0.55, -s * 0.05 - flap);
          ctx.quadraticCurveTo(s * 0.3, -s * 0.3 - flap, 0, -s * 0.1);
          ctx.fill();
          ctx.stroke();
          break;
        }
        case 'embers':
          ctx.globalAlpha = base * (0.5 + 0.5 * Math.sin(p.twinkle * 1.7));
          glowDot(0, 0, s * 1.4, p.color, 0.8);
          ctx.fillStyle = '#fff1d0';
          ctx.beginPath();
          ctx.arc(0, 0, s / 5, 0, TAU);
          ctx.fill();
          break;
        case 'image':
          if (img) {
            const ratio = img.naturalWidth / img.naturalHeight;
            const w = ratio >= 1 ? s : s * ratio;
            const h = ratio >= 1 ? s / ratio : s;
            ctx.drawImage(img, -w / 2, -h / 2, w, h);
          } else {
            ctx.strokeStyle = 'rgba(255,255,255,0.35)';
            ctx.strokeRect(-s / 2, -s / 2, s, s);
          }
          break;
        default:
          break;
      }
      ctx.restore();
    }

    function drawOverlay(layer, scale) {
      ctx.save();
      switch (layer.type) {
        case 'garland': {
          const list = layer.colors && layer.colors.length ? layer.colors : GARLAND;
          const sags = 3;
          const span = W / sags;
          const top = 6 * scale;
          const depth = 34 * scale;
          const at = (x) => top + depth * Math.sin((Math.PI * (x % span)) / span);
          ctx.strokeStyle = 'rgba(30, 60, 40, 0.9)';
          ctx.lineWidth = Math.max(1.2, 2.5 * scale);
          ctx.beginPath();
          for (let x = 0; x <= W; x += 4) ctx.lineTo(x, at(x));
          ctx.stroke();
          const step = 46 * scale;
          let i = 0;
          for (let x = step / 2; x < W; x += step, i++) {
            const c = list[i % list.length];
            const on = 0.55 + 0.45 * Math.sin(t * 2.2 + i * 1.7);
            const y = at(x) + 7 * scale;
            glowDot(x, y, 18 * scale, c, 0.55 * on);
            ctx.fillStyle = c;
            ctx.globalAlpha = 0.6 + 0.4 * on;
            ctx.beginPath();
            ctx.ellipse(x, y, 5 * scale, 7 * scale, 0, 0, TAU);
            ctx.fill();
            ctx.globalAlpha = 1;
          }
          break;
        }
        case 'fog': {
          const c = layer.color || '#ffffff';
          ctx.globalAlpha = layer.opacity ?? 0.4;
          for (let i = 0; i < 6; i++) {
            const x = ((i * W) / 4 + t * (10 + i * 4) * scale) % (W * 1.5) - W * 0.25;
            const y = H * (0.72 + 0.05 * Math.sin(i * 2 + t * 0.3));
            const r = W * (0.28 + 0.05 * (i % 3));
            const g = ctx.createRadialGradient(x, y, 0, x, y, r);
            g.addColorStop(0, rgba(c, 0.55));
            g.addColorStop(1, rgba(c, 0));
            ctx.fillStyle = g;
            ctx.fillRect(x - r, y - r, r * 2, r * 2);
          }
          break;
        }
        case 'glow': {
          const c = layer.color || '#ffd27a';
          const left = layer.corner === 'top-left';
          const x = left ? W * 0.06 : W * 0.94;
          const y = H * 0.04;
          if (layer.rays) {
            ctx.save();
            ctx.translate(x, y);
            ctx.rotate(t * 0.05);
            for (let i = 0; i < 12; i++) {
              ctx.rotate(TAU / 12);
              const g = ctx.createLinearGradient(0, 0, W * 0.9, 0);
              g.addColorStop(0, rgba(c, 0.22));
              g.addColorStop(1, rgba(c, 0));
              ctx.fillStyle = g;
              ctx.beginPath();
              ctx.moveTo(0, 0);
              ctx.lineTo(W * 0.9, -W * 0.05);
              ctx.lineTo(W * 0.9, W * 0.05);
              ctx.closePath();
              ctx.fill();
            }
            ctx.restore();
          }
          glowDot(x, y, W * 0.7, c, 0.45 + 0.05 * Math.sin(t));
          glowDot(x, y, W * 0.16, '#fff8e0', 0.85);
          break;
        }
        case 'moon': {
          const x = W * 0.84;
          const y = H * 0.2;
          const r = W * 0.055;
          glowDot(x, y, r * 4, '#ffc878', 0.3 + 0.04 * Math.sin(t * 1.2));
          const g = ctx.createRadialGradient(x - r * 0.3, y - r * 0.3, r * 0.1, x, y, r);
          g.addColorStop(0, '#fff6d8');
          g.addColorStop(1, '#f2d28c');
          ctx.fillStyle = g;
          ctx.beginPath();
          ctx.arc(x, y, r, 0, TAU);
          ctx.fill();
          ctx.fillStyle = 'rgba(190, 150, 90, 0.35)';
          for (const [dx, dy, rr] of [[-0.3, -0.2, 0.18], [0.25, 0.1, 0.14], [-0.05, 0.4, 0.1]]) {
            ctx.beginPath();
            ctx.arc(x + dx * r, y + dy * r, rr * r, 0, TAU);
            ctx.fill();
          }
          break;
        }
        case 'aurora': {
          const list = layer.colors && layer.colors.length ? layer.colors : AURORA;
          ctx.globalCompositeOperation = 'lighter';
          list.forEach((c, i) => {
            const base = H * (0.1 + i * 0.06);
            ctx.beginPath();
            ctx.moveTo(0, base);
            for (let x = 0; x <= W; x += 8) {
              const y = base + Math.sin(x / (W * 0.18) + t * 0.5 + i * 1.3) * H * 0.05 + Math.sin(x / (W * 0.07) + t * 0.9) * H * 0.012;
              ctx.lineTo(x, y);
            }
            ctx.lineTo(W, base + H * 0.28);
            ctx.lineTo(0, base + H * 0.28);
            ctx.closePath();
            const g = ctx.createLinearGradient(0, base - H * 0.05, 0, base + H * 0.28);
            g.addColorStop(0, rgba(c, 0.32));
            g.addColorStop(1, rgba(c, 0));
            ctx.fillStyle = g;
            ctx.fill();
          });
          break;
        }
        default:
          break;
      }
      ctx.restore();
    }

    // Mock launcher: sky, hills, title and the JOUER button (accent).
    function drawBackground(theme) {
      const sky = ctx.createLinearGradient(0, 0, 0, H);
      sky.addColorStop(0, '#1a2233');
      sky.addColorStop(0.65, '#10141c');
      sky.addColorStop(1, '#0b0c0f');
      ctx.fillStyle = sky;
      ctx.fillRect(0, 0, W, H);
      ctx.fillStyle = '#171d28';
      ctx.beginPath();
      ctx.moveTo(0, H * 0.7);
      for (let x = 0; x <= W; x += W / 8) ctx.lineTo(x, H * (0.62 + 0.06 * Math.sin(x * 0.013 + 1)));
      ctx.lineTo(W, H);
      ctx.lineTo(0, H);
      ctx.fill();
      ctx.fillStyle = '#12161e';
      ctx.beginPath();
      ctx.moveTo(0, H * 0.82);
      for (let x = 0; x <= W; x += W / 10) ctx.lineTo(x, H * (0.78 + 0.04 * Math.sin(x * 0.021)));
      ctx.lineTo(W, H);
      ctx.lineTo(0, H);
      ctx.fill();
      if (theme.tint) {
        ctx.fillStyle = rgba(theme.tint, theme.tintStrength ?? 0.3);
        ctx.fillRect(0, 0, W, H);
      }
    }

    function drawUi(theme, scale) {
      const accent = theme.accent || '#3ddc84';
      ctx.save();
      ctx.fillStyle = '#ffffff';
      ctx.font = `800 ${Math.round(30 * scale * 2)}px Outfit, system-ui, sans-serif`;
      ctx.textBaseline = 'top';
      ctx.fillText('All the Mod', 22 * scale * 2, 22 * scale * 2);
      ctx.fillStyle = 'rgba(233, 236, 241, 0.7)';
      ctx.font = `500 ${Math.round(13 * scale * 2)}px Outfit, system-ui, sans-serif`;
      ctx.fillText('Saison 3', 24 * scale * 2, 60 * scale * 2);
      // bottom bar
      ctx.fillStyle = 'rgba(11, 12, 15, 0.72)';
      ctx.fillRect(0, H - 54 * scale * 2, W, 54 * scale * 2);
      const bw = 150 * scale * 2;
      const bh = 36 * scale * 2;
      const bx = W - bw - 18 * scale * 2;
      const by = H - bh - 9 * scale * 2;
      ctx.fillStyle = accent;
      ctx.beginPath();
      ctx.roundRect(bx, by, bw, bh, 9 * scale * 2);
      ctx.fill();
      const n = parseInt(accent.slice(1), 16);
      const light = (0.299 * ((n >> 16) & 255) + 0.587 * ((n >> 8) & 255) + 0.114 * (n & 255)) > 150;
      ctx.fillStyle = light ? '#06210f' : '#ffffff';
      ctx.font = `800 ${Math.round(16 * scale * 2)}px Outfit, system-ui, sans-serif`;
      ctx.textAlign = 'center';
      ctx.textBaseline = 'middle';
      ctx.fillText('JOUER', bx + bw / 2, by + bh / 2 + 1);
      ctx.textAlign = 'left';
      ctx.fillStyle = 'rgba(233, 236, 241, 0.55)';
      ctx.beginPath();
      ctx.arc(30 * scale * 2, H - 27 * scale * 2, 12 * scale * 2, 0, TAU);
      ctx.fill();
      ctx.fillRect(50 * scale * 2, H - 32 * scale * 2, 90 * scale * 2, 10 * scale * 2);
      ctx.restore();
    }

    function draw(now) {
      frame = requestAnimationFrame(draw);
      const dt = Math.min(0.05, last ? (now - last) / 1000 : 0) * (reduce.matches ? 0.4 : 1);
      last = now;
      t += dt;
      resize();
      const theme = getTheme() || { layers: [] };
      const scale = W / REF_WIDTH;
      drawBackground(theme);
      for (const layer of theme.layers || []) {
        if (layer.type === 'particles') stepParticles(layer, dt, scale);
        else drawOverlay(layer, scale);
      }
      drawUi(theme, scale);
    }

    return {
      start() {
        if (!frame) {
          last = 0;
          frame = requestAnimationFrame(draw);
        }
      },
      stop() {
        cancelAnimationFrame(frame);
        frame = 0;
      },
    };
  }

  window.ThemePreview = { create, KINDS };
})();
