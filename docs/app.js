(() => {
  const UI = {
    en: {
      vpnOff: "VPN Off",
      vpnOn: "VPN On",
      title: "Two-way request & response routing",
      subtitleOn: "See every stop when you send a request (→) and every stop when the reply comes back (←).",
      subtitleOff: "Without VPN, both your request (→) and the website's reply (←) go straight through your Wi-Fi and ISP.",
      laneSend: "SEND →",
      laneRecv: "← RECV",
      trailSend: "Sending (→)",
      trailRecv: "Receiving (←)",
      prev: "← Back",
      next: "Next →",
      reset: "↺ Reset",
      seenLabel: "Website sees IP",
      pathLabel: "Two-way path",
      ispLabel: "ISP sees",
      ispOn: "Encrypted UDP → Server IP (hides sites)",
      ispOff: "Website IP you visit",
      play: "▶ Play",
      pause: "⏸ Pause",
      sendDirOn: "Sending → Request going to website (via VPN)",
      recvDirOn: "Receiving ← Response coming back (via VPN)",
      sendDirOff: "Sending → Direct request (No VPN)",
      recvDirOff: "Receiving ← Direct response (No VPN)",
    },
    hi: {
      vpnOff: "VPN Band",
      vpnOn: "VPN Chalu",
      title: "Two-way request & response routing",
      subtitleOn: "Jab bhej rahe ho (→) to kahan-kahan ja raha hai, aur jab wapas aa raha hai (←) to kahan-kahan se aa raha hai.",
      subtitleOff: "Bina VPN ke bhejne (→) aur wapas lene (←) dono me traffic seedha Wi-Fi aur ISP se hi jaata-aata hai.",
      laneSend: "BHEJ →",
      laneRecv: "← AA RAHA",
      trailSend: "Bhej raha hoon (→)",
      trailRecv: "Aa raha hai (←)",
      prev: "← Peeche",
      next: "Aage →",
      reset: "↺ Reset",
      seenLabel: "Website ko dikhta hai",
      pathLabel: "Two-way rasta",
      ispLabel: "ISP ko kya dikhta hai",
      ispOn: "Encrypted UDP → Server IP (site hidden)",
      ispOff: "Direct website ka IP",
      play: "▶ Play",
      pause: "⏸ Pause",
      sendDirOn: "Bhej raha hoon → Request website tak ja rahi hai (VPN se)",
      recvDirOn: "Aa raha hai ← Response wapas aa raha hai (VPN se)",
      sendDirOff: "Bhej raha hoon → Direct request (Bina VPN)",
      recvDirOff: "Aa raha hai ← Direct response (Bina VPN)",
    },
  };

  const VPN_ON = {
    stops: [
      { icon: "💻", name: "Your PC", short: "PC", sub: "Browser / App" },
      { icon: "🛡️", name: "Xvpn Adapter", short: "Xvpn", sub: "Wintun · 10.8.0.2" },
      { icon: "🏢", name: "Wi-Fi / ISP", short: "ISP", sub: "UDP :51820" },
      { icon: "🖥️", name: "VPN Server", short: "Server", sub: "tun0 · NAT" },
      { icon: "🌐", name: "Website", short: "Site", sub: "e.g. google.com" },
    ],
    steps: [
      // ── SENDING (→) ──
      {
        stop: 0, dir: "send", pill: "REQ", ip: "From: 10.8.0.2", ipTone: "",
        title: { en: "1. Sending: Your PC makes a request", hi: "1. Bhej rahe ho: PC request banata hai" },
        desc: {
          en: "You open a website. Windows checks its routes and forwards the request into Xvpn's virtual adapter.",
          hi: "Aap website kholte ho. Windows routing dekh kar request ko Xvpn ke virtual adapter par bhej deta hai.",
        },
      },
      {
        stop: 1, dir: "send", pill: "ENC", ip: "Encrypted (XChaCha20)", ipTone: "ok",
        title: { en: "2. Sending: Xvpn encrypts & wraps in UDP", hi: "2. Bhej rahe ho: Xvpn encrypt karke UDP banata hai" },
        desc: {
          en: "Wintun catches the packet (from 10.8.0.2), encrypts it with XChaCha20-Poly1305 (256-bit key), and wraps it in UDP :51820.",
          hi: "Wintun packet pakad kar XChaCha20-Poly1305 (256-bit key) se encrypt karta hai aur UDP :51820 me wrap kar deta hai.",
        },
      },
      {
        stop: 2, dir: "send", pill: "ISP", ip: "Encrypted → Server:51820", ipTone: "ok",
        title: { en: "3. Sending: Travels through Wi-Fi & ISP", hi: "3. Bhej rahe ho: Wi-Fi aur ISP se jaata hai" },
        desc: {
          en: "Traffic still goes through your Wi-Fi & ISP physically (/32 bypass prevents loops), but the ISP only sees encrypted UDP going to your server IP — not the website inside.",
          hi: "Packet physically Wi-Fi aur ISP se hi jaata hai, par ISP ko sirf encrypted data aur Server IP dikhta hai — andar ki website nahi.",
        },
      },
      {
        stop: 3, dir: "send", pill: "NAT", ip: "Decrypted · 10.8.0.2 → Server", ipTone: "ok",
        title: { en: "4. Sending: Server decrypts & swaps IP", hi: "4. Bhej rahe ho: Server decrypt karke bhejta hai" },
        desc: {
          en: "Server authenticates & decrypts the packet, rejects replays, saves your endpoint (10.8.0.2), swaps source IP to its own (NAT), and sends it out.",
          hi: "Server packet verify + decrypt karta hai, replay block karta hai, source IP apna (NAT) banata hai, aur website ko bhejta hai.",
        },
      },
      {
        stop: 4, dir: "send", pill: "SITE", ip: "Website sees: Server IP", ipTone: "ok",
        title: { en: "5. Sending: Website receives request", hi: "5. Bhej rahe ho: Website ko request milti hai" },
        desc: {
          en: "The website only sees the VPN Server's IP — not your real IP.",
          hi: "Website ko sirf VPN Server ka IP dikhta hai — aapka real IP nahi.",
        },
      },
      // ── RECEIVING (←) ──
      {
        stop: 4, dir: "recv", pill: "RES", ip: "Reply → Server IP", ipTone: "ok",
        title: { en: "6. Receiving: Website sends reply", hi: "6. Aa raha hai: Website reply bhejti hai" },
        desc: {
          en: "The website sends the webpage response back to the VPN Server's public IP.",
          hi: "Website response ko VPN Server ke public IP par wapas bhejti hai.",
        },
      },
      {
        stop: 3, dir: "recv", pill: "TBL", ip: "Lookup: 10.8.0.2", ipTone: "ok",
        title: { en: "7. Receiving: Server finds your tunnel", hi: "7. Aa raha hai: Server aapko dhoondhta hai" },
        desc: {
          en: "Linux NAT restores dst 10.8.0.2. Server looks it up in ClientTable and sends the reply back as UDP :51820.",
          hi: "Linux NAT dst 10.8.0.2 wapas lagata hai. Server ClientTable dekh kar reply aapke UDP port par bhej deta hai.",
        },
      },
      {
        stop: 2, dir: "recv", pill: "ISP", ip: "Server:51820 → Wi-Fi/ISP", ipTone: "ok",
        title: { en: "8. Receiving: Returns via ISP & Wi-Fi", hi: "8. Aa raha hai: ISP aur Wi-Fi se wapas" },
        desc: {
          en: "The UDP reply travels back across your ISP and Wi-Fi router straight to your PC.",
          hi: "UDP reply ISP aur Wi-Fi router ke through wapas aapke PC tak aata hai.",
        },
      },
      {
        stop: 1, dir: "recv", pill: "DEC", ip: "Decrypted → Wintun", ipTone: "ok",
        title: { en: "9. Receiving: Xvpn decrypts & checks reply", hi: "9. Aa raha hai: Xvpn decrypt karta hai" },
        desc: {
          en: "Xvpn authenticates & decrypts the reply, blocks tampered or replayed packets, and injects it into Wintun.",
          hi: "Xvpn reply ko verify + decrypt karta hai, replay/tamper block karta hai, aur Wintun me inject karta hai.",
        },
      },
      {
        stop: 0, dir: "recv", pill: "DONE", ip: "Shown in browser", ipTone: "ok",
        title: { en: "10. Receiving: Website loads on your PC", hi: "10. Aa raha hai: Browser me page khulta hai" },
        desc: {
          en: "Windows hands the response to your browser. Full two-way round trip complete!",
          hi: "Windows response aapke browser ko de deta hai. Poora two-way round trip complete!",
        },
      },
    ],
  };

  const VPN_OFF = {
    stops: [
      { icon: "💻", name: "Your PC", short: "PC", sub: "Real IP" },
      { icon: "📶", name: "Wi-Fi Router", short: "Router", sub: "192.168.1.1" },
      { icon: "🏢", name: "ISP", short: "ISP", sub: "Sees site IP" },
      { icon: "🌐", name: "Website", short: "Site", sub: "Sees real IP" },
    ],
    steps: [
      // ── SENDING (→) ──
      {
        stop: 0, dir: "send", pill: "REQ", ip: "From: Your Real IP", ipTone: "warn",
        title: { en: "1. Sending: Your PC makes a request", hi: "1. Bhej rahe ho: PC request banata hai" },
        desc: {
          en: "With VPN off, Windows uses your normal default route (0.0.0.0/0).",
          hi: "VPN band hone par Windows aapka normal default route (0.0.0.0/0) use karta hai.",
        },
      },
      {
        stop: 1, dir: "send", pill: "LAN", ip: "PC → 192.168.1.1", ipTone: "warn",
        title: { en: "2. Sending: Goes straight to Wi-Fi router", hi: "2. Bhej rahe ho: Seedha Wi-Fi router" },
        desc: {
          en: "No virtual adapter is in between — it leaves directly through your router.",
          hi: "Beech me koi Xvpn adapter nahi hai — request seedha router par jaati hai.",
        },
      },
      {
        stop: 2, dir: "send", pill: "ISP", ip: "ISP sees website IP", ipTone: "warn",
        title: { en: "3. Sending: ISP forwards to website", hi: "3. Bhej rahe ho: ISP website ko bhejta hai" },
        desc: {
          en: "Your ISP sees the exact destination IP of the website and routes it directly.",
          hi: "ISP ko seedha website ka IP dikhta hai aur wo directly connect kar deta hai.",
        },
      },
      {
        stop: 3, dir: "send", pill: "SITE", ip: "Website sees: Real IP", ipTone: "warn",
        title: { en: "4. Sending: Website receives request", hi: "4. Bhej rahe ho: Website ko request milti hai" },
        desc: {
          en: "The website sees your real public IP address directly.",
          hi: "Website seedha aapka asli public IP address dekh leti hai.",
        },
      },
      // ── RECEIVING (←) ──
      {
        stop: 3, dir: "recv", pill: "RES", ip: "Reply → Your Real IP", ipTone: "ok",
        title: { en: "5. Receiving: Website sends reply", hi: "5. Aa raha hai: Website reply bhejti hai" },
        desc: {
          en: "The website sends the webpage response straight back toward your real IP.",
          hi: "Website response ko seedha aapke asli IP par wapas bhejti hai.",
        },
      },
      {
        stop: 2, dir: "recv", pill: "ISP", ip: "ISP → Your Router", ipTone: "ok",
        title: { en: "6. Receiving: Comes back via ISP", hi: "6. Aa raha hai: ISP se wapas aata hai" },
        desc: {
          en: "Your ISP delivers the response directly back to your home/mobile router.",
          hi: "ISP response ko seedha aapke ghar/mobile router par wapas bhejta hai.",
        },
      },
      {
        stop: 1, dir: "recv", pill: "LAN", ip: "192.168.1.1 → PC", ipTone: "ok",
        title: { en: "7. Receiving: Router passes it to PC", hi: "7. Aa raha hai: Router PC ko deta hai" },
        desc: {
          en: "Your Wi-Fi router forwards the incoming response to your computer.",
          hi: "Wi-Fi router aane wale response ko aapke PC tak pahunchata hai.",
        },
      },
      {
        stop: 0, dir: "recv", pill: "DONE", ip: "Shown in browser", ipTone: "ok",
        title: { en: "8. Receiving: Website loads directly", hi: "8. Aa raha hai: Browser me page khulta hai" },
        desc: {
          en: "Direct round trip complete — fast, with no VPN masking active.",
          hi: "Direct two-way round trip complete — bina VPN IP masking ke.",
        },
      },
    ],
  };

  let lang = "en";
  let vpnEnabled = true;
  let stepIndex = 0;
  let timer = null;

  const stopsEl = document.getElementById("stops");
  const sendLine = document.getElementById("send-line");
  const recvLine = document.getElementById("recv-line");
  const sendPacket = document.getElementById("packet-send");
  const recvPacket = document.getElementById("packet-recv");
  const sendIcon = document.getElementById("packet-send-icon");
  const recvIcon = document.getElementById("packet-recv-icon");
  const laneSendLabel = document.querySelector(".lane-send");
  const trailSendTitle = document.querySelector(".trail-send-text");
  const trailSendEl = document.getElementById("trail-send");
  const trailRecvEl = document.getElementById("trail-recv");
  const dirPill = document.getElementById("direction-pill");
  const dirText = document.getElementById("direction-text");
  const stepBadge = document.getElementById("step-badge");
  const ipBadge = document.getElementById("ip-badge");
  const stepTitle = document.getElementById("step-title");
  const stepDesc = document.getElementById("step-desc");
  const playBtn = document.getElementById("btn-play");
  const subtitleEl = document.getElementById("subtitle");
  const seenIpEl = document.getElementById("seen-ip");
  const pathLabelEl = document.getElementById("path-label");
  const ispLabelEl = document.getElementById("isp-label");

  function currentFlow() {
    return vpnEnabled ? VPN_ON : VPN_OFF;
  }

  function renderStops() {
    const flow = currentFlow();
    stopsEl.className = `stops cols-${flow.stops.length}`;
    stopsEl.innerHTML = flow.stops
      .map(
        (s, i) => `
      <div class="stop" data-stop="${i}" role="button" tabindex="0">
        <div class="stop-icon">${s.icon}</div>
        <div class="stop-name">${s.name}</div>
        <div class="stop-sub">${s.sub}</div>
      </div>`
      )
      .join("");

    stopsEl.querySelectorAll(".stop").forEach((el) => {
      const jump = () => {
        const idx = Number(el.dataset.stop);
        // If already viewing a recv step, jump to recv step for that node; otherwise send step.
        const prefDir = flow.steps[stepIndex]?.dir || "send";
        let match = flow.steps.findIndex((st) => st.stop === idx && st.dir === prefDir);
        if (match === -1) match = flow.steps.findIndex((st) => st.stop === idx);
        if (match !== -1) {
          stopPlay();
          stepIndex = match;
          renderStep();
        }
      };
      el.addEventListener("click", jump);
      el.addEventListener("keydown", (e) => {
        if (e.key === "Enter" || e.key === " ") jump();
      });
    });
  }

  function renderTrails() {
    const flow = currentFlow();
    const buildTrail = (dir, container, arrow) => {
      const items = flow.steps
        .map((st, idx) => ({ st, idx }))
        .filter((x) => x.st.dir === dir);

      container.innerHTML = items
        .map(({ st, idx }, pos) => {
          const isCurrent = idx === stepIndex;
          const isDone = idx < stepIndex;
          const offCls = dir === "send" && !vpnEnabled ? " off" : "";
          const stateCls = isCurrent
            ? `current-${dir}${offCls}`
            : isDone
            ? `done-${dir}${offCls}`
            : "";
          const chip = `<button type="button" class="trail-chip ${stateCls}" data-step="${idx}">${flow.stops[st.stop].short}</button>`;
          return pos < items.length - 1 ? `${chip}<span class="trail-arrow">${arrow}</span>` : chip;
        })
        .join("");

      container.querySelectorAll(".trail-chip").forEach((btn) => {
        btn.addEventListener("click", () => {
          stopPlay();
          stepIndex = Number(btn.dataset.step);
          renderStep();
        });
      });
    };

    buildTrail("send", trailSendEl, "→");
    buildTrail("recv", trailRecvEl, "→");
  }

  function renderStep() {
    const flow = currentFlow();
    const st = flow.steps[stepIndex];
    const t = UI[lang];
    const count = flow.stops.length;
    const isRecv = st.dir === "recv";
    const pct = count > 1 ? (st.stop / (count - 1)) * 100 : 0;

    // Two parallel animated lanes
    sendLine.className = `track-line send-line${!vpnEnabled ? " off" : ""}${!isRecv ? " active-lane" : ""}`;
    recvLine.className = `track-line recv-line${isRecv ? " active-lane" : ""}`;
    laneSendLabel.className = `lane-label lane-send${!vpnEnabled ? " off" : ""}`;
    trailSendTitle.className = `trail-title trail-send-text${!vpnEnabled ? " off" : ""}`;

    if (!isRecv) {
      sendPacket.style.left = `${pct}%`;
      sendIcon.textContent = st.pill;
      sendPacket.className = `packet packet-send visible${!vpnEnabled ? " off" : ""}`;
      recvPacket.className = "packet packet-recv";
    } else {
      recvPacket.style.left = `${pct}%`;
      recvIcon.textContent = st.pill;
      recvPacket.className = "packet packet-recv visible";
      sendPacket.className = `packet packet-send${!vpnEnabled ? " off" : ""}`;
    }

    dirPill.className = `direction-pill${isRecv ? " reply" : !vpnEnabled ? " direct" : ""}`;
    dirText.textContent = vpnEnabled
      ? isRecv ? t.recvDirOn : t.sendDirOn
      : isRecv ? t.recvDirOff : t.sendDirOff;

    stopsEl.querySelectorAll(".stop").forEach((el, i) => {
      el.classList.remove("active", "reply", "off");
      if (i === st.stop) {
        el.classList.add("active");
        if (isRecv) el.classList.add("reply");
        else if (!vpnEnabled) el.classList.add("off");
      }
    });

    stepBadge.textContent = `STEP ${stepIndex + 1} / ${flow.steps.length}`;
    ipBadge.textContent = st.ip;
    ipBadge.className = `ip-badge ${st.ipTone}`.trim();
    stepTitle.textContent = st.title[lang];
    stepDesc.textContent = st.desc[lang];

    subtitleEl.textContent = vpnEnabled ? t.subtitleOn : t.subtitleOff;
    seenIpEl.textContent = vpnEnabled ? "VPN Server IP" : lang === "hi" ? "Aapka Real IP" : "Your Real IP";
    seenIpEl.className = vpnEnabled ? "ip-hidden" : "ip-exposed";
    pathLabelEl.textContent = vpnEnabled
      ? "PC ⇄ Xvpn ⇄ ISP ⇄ Server ⇄ Site"
      : "PC ⇄ Router ⇄ ISP ⇄ Site";
    ispLabelEl.textContent = vpnEnabled ? t.ispOn : t.ispOff;
    ispLabelEl.className = vpnEnabled ? "ip-hidden" : "ip-exposed";
    playBtn.textContent = timer ? t.pause : t.play;

    renderTrails();
  }

  function applyLanguage(nextLang) {
    lang = nextLang;
    document.querySelectorAll("[data-lang]").forEach((b) => {
      b.classList.toggle("active", b.dataset.lang === lang);
    });
    document.querySelectorAll("[data-i18n]").forEach((el) => {
      const val = UI[lang][el.dataset.i18n];
      if (val) el.textContent = val;
    });
    renderStep();
  }

  function stopPlay() {
    if (timer) {
      clearInterval(timer);
      timer = null;
      playBtn.textContent = UI[lang].play;
    }
  }

  function togglePlay() {
    if (timer) {
      stopPlay();
      return;
    }
    playBtn.textContent = UI[lang].pause;
    timer = setInterval(() => {
      stepIndex = (stepIndex + 1) % currentFlow().steps.length;
      renderStep();
    }, 1850);
  }

  document.getElementById("mode-on").addEventListener("click", () => {
    stopPlay();
    vpnEnabled = true;
    stepIndex = 0;
    document.getElementById("mode-on").classList.add("active");
    document.getElementById("mode-off").classList.remove("active");
    renderStops();
    renderStep();
  });

  document.getElementById("mode-off").addEventListener("click", () => {
    stopPlay();
    vpnEnabled = false;
    stepIndex = 0;
    document.getElementById("mode-off").classList.add("active");
    document.getElementById("mode-on").classList.remove("active");
    renderStops();
    renderStep();
  });

  document.querySelectorAll("[data-lang]").forEach((btn) => {
    btn.addEventListener("click", () => applyLanguage(btn.dataset.lang));
  });

  document.getElementById("btn-next").addEventListener("click", () => {
    stopPlay();
    stepIndex = (stepIndex + 1) % currentFlow().steps.length;
    renderStep();
  });

  document.getElementById("btn-prev").addEventListener("click", () => {
    stopPlay();
    const len = currentFlow().steps.length;
    stepIndex = (stepIndex - 1 + len) % len;
    renderStep();
  });

  document.getElementById("btn-reset").addEventListener("click", () => {
    stopPlay();
    stepIndex = 0;
    renderStep();
  });

  playBtn.addEventListener("click", togglePlay);

  renderStops();
  renderStep();
})();
