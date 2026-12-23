/* Питомцы островка: рисунки, наряды, любимая еда и коронные номера. Клетка 32 на 32, ноги у y=28. */
const PETS = (() => {
  // лицо у всех одного устройства: .open моргает, .smile радуется, .shut спит
  const face = (y, gap, ink, { rx = 1.6, ry = 2.2, cheek = '#ff9db5', far = 3.3, spark = '#fff' } = {}) => {
    const at = [16 - gap, 16 + gap], arc = d => at.map(x => `M${x - 1.8} ${d}`);
    return (cheek ? `<g fill="${cheek}" opacity=".75">${[16 - gap - far, 16 + gap + far].map(x => `<circle cx="${x}" cy="${y + 3}" r="1.500"/>`).join('')}</g>` : '')
      + `<g class="eyes"><g class="open" style="transform-origin:16px ${y}px" fill="${ink}">${at.map(x => `<ellipse cx="${x}" cy="${y}" rx="${rx}" ry="${ry}"/><circle cx="${x + rx * .35}" cy="${y - ry * .4}" r="${rx * .32}" fill="${spark}"/>`).join('')}</g>`
      + `<path class="arc smile" style="stroke:${ink}" d="${arc(y + .7).map(p => p + 'q1.8-2.6 3.6 0').join('')}"/><path class="arc shut" style="stroke:${ink}" d="${arc(y).map(p => p + 'q1.8 1.9 3.6 0').join('')}"/></g>`;
  };
  const mouth = (y, ink = '#7a2438') => `<ellipse class="mouth" style="transform-origin:16px ${y}px" cx="16" cy="${y}" rx="1.700" ry="1.900" fill="${ink}"/>`;
  const pets = {
    cloud: { name:'Облачко', food:'💧', trick:'rain', head:[16, 8.4, 1], eyes:18, from:'#eef4ff', to:'#9fb9ff', draw: f =>
      `<path fill="#7f9bee" d="M10.500 24h3v3.200a1.500 1.500 0 0 1-3 0zM18.500 24h3v3.200a1.500 1.500 0 0 1-3 0z"/>
       <path fill="${f}" d="M8.500 25.500a6 6 0 0 1-1.300-11.850A6.300 6.300 0 0 1 12.600 8.300a7 7 0 0 1 11.500 4.200A6.600 6.600 0 0 1 23.500 25.500z"/>${face(18, 3.2, '#26325c')}${mouth(21.6)}` },
    cat: { name:'Рыжик', food:'🐟', trick:'purr', head:[16, 9.6, .95], eyes:17, from:'#ffd9a8', to:'#f39a4f', draw: f =>
      `<path class="wag" style="transform-origin:23px 25px" d="M23 25.500q5.500-.500 5-5.500t-2-4" fill="none" stroke="#e58a40" stroke-width="3" stroke-linecap="round"/>
       <path fill="${f}" d="M7.200 12.500 7.600 5.900q.2-1.300 1.300-.5l4 3.200h6.200l4-3.200q1.100-.8 1.300.5l.4 6.600q1.200 2.400 1.200 5.500c0 6-4 9.500-10 9.500S6 24 6 18q0-3.100 1.200-5.500z"/>
       <path fill="#ff9db5" d="M9 8.300 9.200 11.200 11.300 9.600zM23 8.300 22.800 11.200 20.700 9.600z"/><path d="M16 9.500v2.700M13.400 10l.4 2M18.600 10l-.4 2" stroke="#d9803a" stroke-width="1.300" stroke-linecap="round"/>
       <path fill="#fff3e2" d="M12.200 27q-1.200-6 3.800-6t3.800 6z"/>${face(17, 3.6, '#4a2410', { far:3 })}<path fill="#e8637f" d="M15 19.700h2l-1 1.200z"/>${mouth(21.9)}` },
    fox: { name:'Лисёнок', food:'🍓', trick:'spin', head:[16, 9.8, .9], eyes:17.4, from:'#ffab63', to:'#e5602b', draw: f =>
      `<g class="wag" style="transform-origin:22px 26px"><path fill="#e5602b" d="M21 26.500c5 1.500 10-1.500 9.500-7.500-.2-2.500-2.400-2.800-3.300-.8-1.200 2.800-3 3.300-6 3.800z"/><path fill="#fff" d="M30.500 19c-.2-2.500-2.400-2.800-3.300-.8l-.6 1.300q2 1.400 3.900.9z"/></g>
       <path fill="${f}" d="M6.300 13 5.800 4.900q0-1.500 1.300-.6l5.500 4.200h6.800l5.500-4.200q1.300-.9 1.300.6L25.700 13q1 2.200.9 4.800C26.400 24 22 27.500 16 27.500S5.600 24 5.400 17.800q-.1-2.600.9-4.800z"/>
       <path fill="#4a1c10" d="M7.500 7.300 7.700 11l2.600-1.700zM24.500 7.300 24.300 11l-2.600-1.700z"/>
       <path fill="#fff4ea" d="M5.500 18.500c3.500-.5 6.500 0 10.500 3.300 4-3.300 7-3.800 10.500-3.300-.6 5.800-5 9-10.500 9s-9.900-3.200-10.500-9z"/>${face(17.400, 3.7, '#3c1a10', { cheek:'' })}<ellipse cx="16" cy="21.300" rx="1.500" ry="1.100" fill="#3c1a10"/>${mouth(23.7)}` },
    penguin: { name:'Пингвин', food:'🦐', trick:'flap', head:[16, 7.6, .95], eyes:15, from:'#6f8ad0', to:'#33457c', draw: f =>
      `<path fill="#ffa53d" d="M9.500 28.300q0-2.300 3-2.300t3 2.300zM16.500 28.300q0-2.300 3-2.300t3 2.300z"/>
       <path class="flap" style="transform-origin:8px 16px" fill="#33457c" d="M8.500 14.500C5 17 4 20.500 4.800 23.300c2.200-.6 4-2.300 4.700-4.800z"/><path class="flap r" style="transform-origin:24px 16px" fill="#33457c" d="M23.500 14.500c3.500 2.500 4.500 6 3.700 8.800-2.200-.6-4-2.300-4.700-4.800z"/>
       <path fill="${f}" d="M16 6.500c5.500 0 8.700 4.300 8.700 11 0 6.500-3.200 10-8.700 10s-8.700-3.500-8.700-10c0-6.700 3.200-11 8.700-11z"/>
       <path fill="#f7faff" d="M16 13.500c1.300-2.200 6-2 6 2.600 0 6.900-1.700 10.400-6 10.400s-6-3.500-6-10.400c0-4.600 4.700-4.800 6-2.600z"/>${face(15.400, 2.9, '#1d2748', { rx:1.4, ry:1.9, far:2.5 })}<path fill="#ffa53d" d="M14.200 18.300h3.600L16 20.500z"/>${mouth(21.6)}` },
    slime: { name:'Капелька', food:'🍏', trick:'splat', head:[16, 11.2, 1], eyes:19, from:'#c5ffd9', to:'#35c988', draw: f =>
      `<path fill="${f}" opacity=".94" d="M16 10c6.500 0 11 6.200 11 12 0 4-2.600 5.500-11 5.500S5 26 5 22c0-5.800 4.500-12 11-12z"/>
       <path d="M9.500 16.500q1.300-2.700 3.700-3.900" stroke="#fff" stroke-width="1.700" stroke-linecap="round" fill="none" opacity=".85"/><circle cx="23" cy="22.500" r="1" fill="#fff" opacity=".5"/><circle cx="21" cy="25" r=".6" fill="#fff" opacity=".5"/>${face(19.300, 3.2, '#0c4a33')}${mouth(23.2, '#0c4a33')}` },
    ghost: { name:'Призрак', food:'🍬', trick:'vanish', head:[16, 6.6, 1], eyes:15, float:true, from:'#ffffff', to:'#bcaaff', draw: f =>
      `<path fill="${f}" d="M16 5.500c5.500 0 9 4.200 9 10v10.200c0 1.800-1.700 2-2.600.7-.8-1.100-1.900-1.100-2.600 0-.9 1.400-2.300 1.400-3 .1-.3-.6-1.300-.6-1.600 0-.7 1.300-2.100 1.300-3-.1-.7-1.100-1.800-1.100-2.600 0-.9 1.300-2.600 1.100-2.600-.7V15.500c0-5.800 3.500-10 9-10z"/>
       <path class="flap" style="transform-origin:8px 18px" fill="#cbbcff" d="M7.600 16.500c-2.400.8-3.600 2.400-3.400 4 1.700.4 3 0 3.900-1z"/><path class="flap r" style="transform-origin:24px 18px" fill="#cbbcff" d="M24.400 16.500c2.400.8 3.600 2.400 3.400 4-1.700.4-3 0-3.900-1z"/>${face(15.300, 3.1, '#3b2d6b', { ry:2.5 })}${mouth(19.900, '#3b2d6b')}` },
    robot: { name:'Винтик', food:'🔋', trick:'boot', head:[16, 7.6, .95], eyes:15.8, from:'#eef3f9', to:'#93a6bf', draw: f =>
      `<path d="M16 8V4.500" stroke="#93a6bf" stroke-width="1.500"/><circle class="bulb" cx="16" cy="3.600" r="1.900" fill="#ff7a6b"/>
       <rect x="4.300" y="13.500" width="3" height="6" rx="1.500" fill="#7d8fa8"/><rect x="24.700" y="13.500" width="3" height="6" rx="1.500" fill="#7d8fa8"/><path fill="#7d8fa8" d="M10.500 24h3.500v4h-3.500zM18 24h3.500v4H18z"/>
       <rect x="6.500" y="7.500" width="19" height="18" rx="5.500" fill="${f}"/><rect x="8.800" y="10" width="14.400" height="10.500" rx="3.800" fill="#16202d"/>${face(15.300, 3.2, '#5cf0ff', { cheek:'', rx:1.5, ry:2 })}
       <ellipse class="mouth" style="transform-origin:16px 18.600px" cx="16" cy="18.600" rx="1.700" ry="1" fill="#5cf0ff"/><path d="M13 23h6" stroke="#7d8fa8" stroke-width="1.300" stroke-linecap="round"/>` },
    owl: { name:'Совёнок', food:'🌰', trick:'turn', head:[16, 8, .95], eyes:15, from:'#d2b0e8', to:'#8467b8', draw: f =>
      `<path fill="#ffb347" d="M11 28.300q0-2 2-2t2 2zM17 28.300q0-2 2-2t2 2z"/>
       <path fill="${f}" d="M7.300 6.200q-.2-1.400 1.200-.9l3.800 1.900q3.700-.9 7.400 0l3.800-1.900q1.400-.5 1.200.9l-.3 4.300q1.400 3 1.400 7C25.800 23.700 22 27.300 16 27.300S6.200 23.700 6.200 17.500q0-4 1.400-7z"/>
       <path class="flap" style="transform-origin:8px 17px" fill="#6d529f" d="M7 16c-2.200 3-2 6.500.3 8.800 1.800-1.500 2.600-4.300 2-7z"/><path class="flap r" style="transform-origin:24px 17px" fill="#6d529f" d="M25 16c2.200 3 2 6.500-.3 8.800-1.800-1.500-2.600-4.300-2-7z"/>
       <path fill="#f4e9fb" d="M16 19.500c3.200 0 4.800 1.800 4.800 4.200 0 2.200-2 3.200-4.800 3.200s-4.800-1-4.800-3.200c0-2.400 1.600-4.200 4.800-4.200z"/><path d="M13.500 23q1.200 1.200 2.500 0 1.300 1.200 2.500 0" stroke="#c9afe0" stroke-width="1" fill="none" stroke-linecap="round"/>
       <circle cx="12.200" cy="14.500" r="4" fill="#fffaf0"/><circle cx="19.800" cy="14.500" r="4" fill="#fffaf0"/>${face(14.500, 3.8, '#2c1c4a', { cheek:'', rx:2, ry:2.3 })}<path fill="#ffb347" d="M14.700 16.800h2.600L16 19.200z"/>${mouth(20.400)}` },
  };
  // наряды: точка 0,0 стоит на макушке; очки сидят на глазах
  const wear = {
    none: { name:'Без наряда' },
    hat: { name:'Шапка', top:`<path fill="#e5484d" d="M-6.200 1.500C-6.200-3.500-3.500-6-0-6s6.200 2.500 6.200 7.500z"/><rect x="-7.200" y="0" width="14.400" height="3" rx="1.500" fill="#fff"/><circle cx="0" cy="-6.300" r="2" fill="#fff"/>` },
    bow: { name:'Бантик', top:`<g transform="translate(4.500 .500) rotate(14)"><path fill="#ff6fa8" d="M0 0C-2-3-5.500-3.500-5.500 0s3.500 3 5.500 0c2 3 5.500 3.500 5.500 0S2-3 0 0z"/><circle r="1.500" fill="#d9437f"/></g>` },
    crown: { name:'Корона', top:`<path fill="#ffce3d" d="M-5.500 1.500-6.500-5-3-2.300 0-6.500 3-2.300 6.500-5 5.500 1.500z"/><circle cx="0" cy="-1" r="1" fill="#e5484d"/><circle cx="-3.400" cy="-.600" r=".700" fill="#5b9dff"/><circle cx="3.400" cy="-.600" r=".700" fill="#5b9dff"/>` },
    cap: { name:'Цилиндр', top:`<rect x="-4.200" y="-7.500" width="8.400" height="8.500" rx="1.200" fill="#454c60"/><rect x="-4.200" y="-2" width="8.400" height="2" fill="#a98bff"/><rect x="-7.200" y=".300" width="14.400" height="1.900" rx=".950" fill="#6a7389"/>` },
    glasses: { name:'Очки', eyes: g => `<g fill="#11151d" stroke="#8b95ab" stroke-width=".7"><rect x="${16 - g - 2.900}" y="-2.300" width="5.800" height="4.800" rx="2"/><rect x="${16 + g - 2.900}" y="-2.300" width="5.800" height="4.800" rx="2"/><path stroke-width="1" d="M${16 - g + 2} -1.200h${2 * g - 4}"/></g><path d="M${16 - g - 1.500} .800l1.600-2M${16 + g - 1.500} .800l1.600-2" stroke="#fff" stroke-width=".800" stroke-linecap="round" opacity=".7"/>` },
  };
  const gaps = { cloud:3.2, cat:3.6, fox:3.7, penguin:2.9, slime:3.2, ghost:3.1, robot:3.2, owl:3.8 };
  const eyesAt = { cloud:18, cat:17, fox:17.4, penguin:15.4, slime:19.3, ghost:15.3, robot:15.3, owl:14.5 };
  let n = 0;
  /** Готовый рисунок: своё имя у заливки, чтобы несколько рисунков на странице не мешали друг другу. */
  function draw(id, dress = 'none', size = 32){
    const p = pets[id] ?? pets.cloud, w = wear[dress] ?? wear.none, f = 'pf' + n++, [x, y, k] = p.head;
    const extra = w.top ? `<g class="wear" transform="translate(${x} ${y}) scale(${k})">${w.top}</g>` : w.eyes ? `<g class="wear" transform="translate(0 ${eyesAt[id]})">${w.eyes(Math.max(3.3, gaps[id]))}</g>` : '';
    return `<svg width="${size}" height="${size}" viewBox="0 0 32 32"><defs><linearGradient id="${f}" x1="0" y1="0" x2="0" y2="1"><stop stop-color="${p.from}"/><stop offset="1" stop-color="${p.to}"/></linearGradient></defs>${p.draw(`url(#${f})`)}${extra}</svg>`;
  }
  return { pets, wear, draw };
})();
