// The ink basin on heron.stilldash.com: suminagashi marbling on a small
// incompressible fluid. A drop pushes the ink already on the water outward
// (the exact area-preserving map), so drops at one spot leave rings. The
// pointer drags currents; when it stops, the water settles.
(function () {
  "use strict";

  var canvas = document.getElementById("basin");
  if (!canvas) return;
  var root = document.documentElement;
  var reduce = window.matchMedia("(prefers-reduced-motion: reduce)");
  var darkQ = window.matchMedia("(prefers-color-scheme: dark)");

  var gl = canvas.getContext("webgl2", { alpha: false, antialias: false, premultipliedAlpha: false, preserveDrawingBuffer: false });
  if (!gl || !gl.getExtension("EXT_color_buffer_float")) {
    root.classList.add("no-ink");
    return;
  }
  gl.getExtension("OES_texture_float_linear");
  var linearHalf = true;

  var SIM = 128; // velocity grid, short side
  var DYE_MAX = 1024;

  // ---------- shaders ----------
  var VERT = "#version 300 es\nin vec2 p;out vec2 uv;void main(){uv=p*.5+.5;gl_Position=vec4(p,0,1);}";
  function frag(body) { return "#version 300 es\nprecision highp float;in vec2 uv;out vec4 o;" + body; }

  var FS = {
    advect: frag("uniform sampler2D v,s;uniform vec2 tx;uniform float dt,keep;void main(){vec2 q=uv-dt*texture(v,uv).xy*tx;o=keep*texture(s,q);}"),
    splat: frag("uniform sampler2D s;uniform vec2 at,asp;uniform vec3 val;uniform float r;void main(){vec2 d=(uv-at)*asp;o=texture(s,uv)+vec4(val*exp(-dot(d,d)/r),0);}"),
    // A drop of radius r at c: inside, the drop's own colour; outside, what was
    // at c + (p-c)*sqrt(1 - r^2/|p-c|^2) before, i.e. pushed outward.
    drop: frag("uniform sampler2D s;uniform vec2 c,asp;uniform float r;uniform vec2 ink;void main(){vec2 d=(uv-c)*asp;float l=length(d);if(l<r){float e=smoothstep(r,r*.92,l);o=vec4(mix(texture(s,uv).xy,ink,e),0,1);return;}vec2 src=c+(uv-c)*sqrt(max(0.,1.-r*r/(l*l)));o=texture(s,src);}"),
    curl: frag("uniform sampler2D v;uniform vec2 tx;void main(){float L=texture(v,uv-vec2(tx.x,0)).y,R=texture(v,uv+vec2(tx.x,0)).y,B=texture(v,uv-vec2(0,tx.y)).x,T=texture(v,uv+vec2(0,tx.y)).x;o=vec4(.5*(R-L-T+B),0,0,1);}"),
    vort: frag("uniform sampler2D v,w;uniform vec2 tx;uniform float k,dt;void main(){float L=texture(w,uv-vec2(tx.x,0)).x,R=texture(w,uv+vec2(tx.x,0)).x,B=texture(w,uv-vec2(0,tx.y)).x,T=texture(w,uv+vec2(0,tx.y)).x,C=texture(w,uv).x;vec2 f=.5*vec2(abs(T)-abs(B),abs(R)-abs(L));f/=length(f)+1e-4;f*=k*C*vec2(1,-1);o=vec4(texture(v,uv).xy+f*dt,0,1);}"),
    div: frag("uniform sampler2D v;uniform vec2 tx;void main(){float L=texture(v,uv-vec2(tx.x,0)).x,R=texture(v,uv+vec2(tx.x,0)).x,B=texture(v,uv-vec2(0,tx.y)).y,T=texture(v,uv+vec2(0,tx.y)).y;o=vec4(.5*(R-L+T-B),0,0,1);}"),
    jacobi: frag("uniform sampler2D pr,dv;uniform vec2 tx;void main(){float L=texture(pr,uv-vec2(tx.x,0)).x,R=texture(pr,uv+vec2(tx.x,0)).x,B=texture(pr,uv-vec2(0,tx.y)).x,T=texture(pr,uv+vec2(0,tx.y)).x;o=vec4((L+R+B+T-texture(dv,uv).x)*.25,0,0,1);}"),
    grad: frag("uniform sampler2D pr,v;uniform vec2 tx;void main(){float L=texture(pr,uv-vec2(tx.x,0)).x,R=texture(pr,uv+vec2(tx.x,0)).x,B=texture(pr,uv-vec2(0,tx.y)).x,T=texture(pr,uv+vec2(0,tx.y)).x;o=vec4(texture(v,uv).xy-.5*vec2(R-L,T-B),0,1);}"),
    scale: frag("uniform sampler2D s;uniform float k;void main(){o=texture(s,uv)*k;}"),
    // x = indigo, y = carbon. Water and both inks come from the page palette.
    show: frag("uniform sampler2D s;uniform vec3 water,indigo,carbon;void main(){vec2 d=smoothstep(vec2(.12),vec2(.55),texture(s,uv).xy);vec3 c=mix(water,indigo,.82*d.x);c=mix(c,carbon,.78*d.y*(1.-.35*d.x));o=vec4(c,1);}")
  };

  function compile(type, src) {
    var sh = gl.createShader(type);
    gl.shaderSource(sh, src);
    gl.compileShader(sh);
    if (!gl.getShaderParameter(sh, gl.COMPILE_STATUS)) throw new Error(gl.getShaderInfoLog(sh));
    return sh;
  }
  var vs = compile(gl.VERTEX_SHADER, VERT);
  var P = {};
  try {
    Object.keys(FS).forEach(function (k) {
      var pg = gl.createProgram();
      gl.attachShader(pg, vs);
      gl.attachShader(pg, compile(gl.FRAGMENT_SHADER, FS[k]));
      gl.bindAttribLocation(pg, 0, "p");
      gl.linkProgram(pg);
      var u = {};
      var n = gl.getProgramParameter(pg, gl.ACTIVE_UNIFORMS);
      for (var i = 0; i < n; i++) {
        var name = gl.getActiveUniform(pg, i).name;
        u[name] = gl.getUniformLocation(pg, name);
      }
      P[k] = { pg: pg, u: u };
    });
  } catch (e) {
    root.classList.add("no-ink");
    return;
  }

  var buf = gl.createBuffer();
  gl.bindBuffer(gl.ARRAY_BUFFER, buf);
  gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 1, -1, -1, 1, 1, 1]), gl.STATIC_DRAW);
  gl.enableVertexAttribArray(0);
  gl.vertexAttribPointer(0, 2, gl.FLOAT, false, 0, 0);

  function target(w, h) {
    var t = gl.createTexture();
    gl.bindTexture(gl.TEXTURE_2D, t);
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA16F, w, h, 0, gl.RGBA, gl.HALF_FLOAT, null);
    var f = linearHalf ? gl.LINEAR : gl.NEAREST;
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, f);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, f);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
    var fb = gl.createFramebuffer();
    gl.bindFramebuffer(gl.FRAMEBUFFER, fb);
    gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.TEXTURE_2D, t, 0);
    gl.clearColor(0, 0, 0, 1);
    gl.clear(gl.COLOR_BUFFER_BIT);
    return { t: t, fb: fb, w: w, h: h };
  }
  function pair(w, h) {
    var a = target(w, h), b = target(w, h);
    return { r: a, w: b, swap: function () { var x = this.r; this.r = this.w; this.w = x; } };
  }

  var vel, dye, prs, dv, cu, aspect = 1;
  var unit = 0;
  function bind(tex) { gl.activeTexture(gl.TEXTURE0 + unit); gl.bindTexture(gl.TEXTURE_2D, tex.t); return unit++; }
  function run(p, out, set) {
    unit = 0;
    gl.useProgram(p.pg);
    set(p.u);
    gl.bindFramebuffer(gl.FRAMEBUFFER, out ? out.fb : null);
    gl.viewport(0, 0, out ? out.w : canvas.width, out ? out.h : canvas.height);
    gl.drawArrays(gl.TRIANGLE_STRIP, 0, 4);
  }

  function size() {
    var dpr = Math.min(window.devicePixelRatio || 1, 2);
    var w = Math.max(1, Math.round(canvas.clientWidth * dpr));
    var h = Math.max(1, Math.round(canvas.clientHeight * dpr));
    if (w === canvas.width && h === canvas.height && vel) return false;
    canvas.width = w;
    canvas.height = h;
    aspect = w / h;
    var sw = aspect >= 1 ? Math.round(SIM * aspect) : SIM;
    var sh = aspect >= 1 ? SIM : Math.round(SIM / aspect);
    var k = Math.min(1, DYE_MAX / Math.max(w, h));
    var old = dye;
    vel = pair(sw, sh);
    prs = pair(sw, sh);
    dv = target(sw, sh);
    cu = target(sw, sh);
    dye = pair(Math.round(w * k), Math.round(h * k));
    if (old) {
      run(P.scale, dye.w, function (u) { gl.uniform1i(u.s, bind(old.r)); gl.uniform1f(u.k, 1); });
      dye.swap();
    }
    return true;
  }

  // ---------- palette from CSS ----------
  var pal;
  function rgb(name) {
    var v = getComputedStyle(root).getPropertyValue(name).trim();
    var m = /^#?([0-9a-f]{6})$/i.exec(v);
    if (!m) return [0.5, 0.5, 0.5];
    var n = parseInt(m[1], 16);
    return [(n >> 16 & 255) / 255, (n >> 8 & 255) / 255, (n & 255) / 255];
  }
  function readPalette() { pal = { water: rgb("--water"), indigo: rgb("--ink-indigo"), carbon: rgb("--ink-carbon") }; }

  // ---------- operations ----------
  function drop(x, y, r, ink) {
    run(P.drop, dye.w, function (u) {
      gl.uniform1i(u.s, bind(dye.r));
      gl.uniform2f(u.c, x, y);
      gl.uniform2f(u.asp, aspect, 1);
      gl.uniform1f(u.r, r);
      gl.uniform2f(u.ink, ink[0], ink[1]);
    });
    dye.swap();
  }
  function push(x, y, dx, dy, r) {
    run(P.splat, vel.w, function (u) {
      gl.uniform1i(u.s, bind(vel.r));
      gl.uniform2f(u.at, x, y);
      gl.uniform2f(u.asp, aspect, 1);
      gl.uniform3f(u.val, dx, dy, 0);
      gl.uniform1f(u.r, r);
    });
    vel.swap();
  }

  function step(dt) {
    var tx = [1 / vel.r.w, 1 / vel.r.h];
    run(P.curl, cu, function (u) { gl.uniform1i(u.v, bind(vel.r)); gl.uniform2fv(u.tx, tx); });
    run(P.vort, vel.w, function (u) { gl.uniform1i(u.v, bind(vel.r)); gl.uniform1i(u.w, bind(cu)); gl.uniform2fv(u.tx, tx); gl.uniform1f(u.k, 2.5); gl.uniform1f(u.dt, dt); });
    vel.swap();
    run(P.div, dv, function (u) { gl.uniform1i(u.v, bind(vel.r)); gl.uniform2fv(u.tx, tx); });
    run(P.scale, prs.w, function (u) { gl.uniform1i(u.s, bind(prs.r)); gl.uniform1f(u.k, 0.8); });
    prs.swap();
    for (var i = 0; i < 18; i++) {
      run(P.jacobi, prs.w, function (u) { gl.uniform1i(u.pr, bind(prs.r)); gl.uniform1i(u.dv, bind(dv)); gl.uniform2fv(u.tx, tx); });
      prs.swap();
    }
    run(P.grad, vel.w, function (u) { gl.uniform1i(u.pr, bind(prs.r)); gl.uniform1i(u.v, bind(vel.r)); gl.uniform2fv(u.tx, tx); });
    vel.swap();
    run(P.advect, vel.w, function (u) { gl.uniform1i(u.v, bind(vel.r)); gl.uniform1i(u.s, bind(vel.r)); gl.uniform2fv(u.tx, tx); gl.uniform1f(u.dt, dt); gl.uniform1f(u.keep, 0.965); });
    vel.swap();
    run(P.advect, dye.w, function (u) { gl.uniform1i(u.v, bind(vel.r)); gl.uniform1i(u.s, bind(dye.r)); gl.uniform2fv(u.tx, tx); gl.uniform1f(u.dt, dt); gl.uniform1f(u.keep, 0.9997); });
    dye.swap();
  }
  function show() {
    run(P.show, null, function (u) {
      gl.uniform1i(u.s, bind(dye.r));
      gl.uniform3fv(u.water, pal.water);
      gl.uniform3fv(u.indigo, pal.indigo);
      gl.uniform3fv(u.carbon, pal.carbon);
    });
  }

  // ---------- drop sequences: alternate ink and clear water at one spot ----------
  var queue = [];
  var INDIGO = [1, 0], CARBON = [0, 1], CLEAR = [0, 0];
  function rand(a, b) { return a + Math.random() * (b - a); }
  function sequence(x, y, t0) {
    var n = 4 + Math.floor(Math.random() * 4);
    var base = rand(0.04, 0.07);
    for (var i = 0; i < n; i++) {
      var ink = i % 2 === 0 ? (Math.random() < 0.6 ? INDIGO : CARBON) : CLEAR;
      queue.push({ t: t0 + i * 140, x: x, y: y, r: base * rand(0.8, 1.15), ink: ink });
    }
  }
  function spot() { return [rand(0.12, 0.88), rand(0.15, 0.85)]; }

  // Compose a still basin on load, so the first frame already shows marbling.
  function compose() {
    for (var s = 0; s < 6; s++) {
      var p = spot();
      var n = 5 + Math.floor(Math.random() * 4);
      for (var i = 0; i < n; i++) drop(p[0], p[1], rand(0.05, 0.085), i % 2 === 0 ? (s % 3 === 1 ? CARBON : INDIGO) : CLEAR);
      // a slow comb through each set of rings
      push(p[0] + rand(-0.08, 0.08), p[1] + rand(-0.08, 0.08), rand(-1, 1) * 140, rand(-1, 1) * 140, 0.012);
      for (var k = 0; k < 10; k++) step(1 / 60);
    }
  }

  // ---------- pointer ----------
  var last = null, lastMove = 0;
  function local(e) {
    var b = canvas.getBoundingClientRect();
    return [(e.clientX - b.left) / b.width, 1 - (e.clientY - b.top) / b.height];
  }
  canvas.addEventListener("pointermove", function (e) {
    var p = local(e);
    if (last) {
      var dx = (p[0] - last[0]) * aspect, dy = p[1] - last[1];
      if (Math.abs(dx) + Math.abs(dy) > 0.0005) push(p[0], p[1], dx * 3200, dy * 3200, 0.0016);
    }
    last = p;
    lastMove = performance.now();
    wake();
  });
  canvas.addEventListener("pointerleave", function () { last = null; });
  canvas.addEventListener("pointerdown", function (e) {
    var p = local(e);
    sequence(p[0], p[1], performance.now());
    wake();
  });

  // ---------- loop ----------
  var running = false, visible = true, prev = 0, nextAmbient = 0, raf = 0;
  function frame(now) {
    raf = 0;
    if (!visible || document.hidden) { running = false; return; }
    var dt = Math.min((now - prev) / 1000, 1 / 30);
    prev = now;
    if (size()) readPalette();
    while (queue.length && queue[0].t <= now) {
      var d = queue.shift();
      drop(d.x, d.y, d.r, d.ink);
    }
    if (now > nextAmbient && now - lastMove > 2500) {
      var p = spot();
      sequence(p[0], p[1], now);
      push(p[0], p[1], rand(-1, 1) * 90, rand(-1, 1) * 90, 0.006);
      nextAmbient = now + rand(6500, 10000);
    }
    step(dt);
    show();
    raf = requestAnimationFrame(frame);
  }
  function wake() {
    if (reduce.matches) { show(); return; }
    if (running || !visible || document.hidden) return;
    running = true;
    prev = performance.now();
    raf = requestAnimationFrame(frame);
  }

  size();
  readPalette();
  compose();
  show();
  root.classList.add("ink-ready");
  nextAmbient = performance.now() + 1200;

  if ("IntersectionObserver" in window) {
    new IntersectionObserver(function (es) {
      visible = es[0].isIntersecting;
      if (visible) wake();
    }).observe(canvas);
  }
  document.addEventListener("visibilitychange", wake);
  window.addEventListener("resize", function () { if (size()) { readPalette(); show(); } });
  darkQ.addEventListener("change", function () { readPalette(); show(); });
  reduce.addEventListener("change", wake);
  wake();
})();
