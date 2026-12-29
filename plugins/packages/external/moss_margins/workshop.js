"use strict";

const { record } = require("./store.js");

// Only an explicit player move advances a shift. The save contains no
// unrestricted prose, external commands, real people or wall-clock rewards.
const MOVES = { salvage: "s", repair: "r", promise: "p", deliver: "d", beacon: "b" };
const WEATHER = ["潮退后的玻璃滩", "雾里的吊桥", "生锈的旧船坞", "刚停雨的灯塔"];
const CLUES = [
  "岸边亮起第一盏回信灯，信纸上只有一个三角形。",
  "三角形的另一头，是沉在海里的天文馆。穹顶还在缓慢旋转。",
  "镜面拼出一张旧星图。原来每盏灯，都在替一艘小船记住回家的方向。",
  "雾散了几分钟。新来的修理师把一把钥匙交给你，钥匙上刻着明天的潮位。",
];
const FORMAT = "FOG1-";

function restore(code) {
  if (typeof code !== "string" || !/^FOG1-[srpdb]{0,4096}$/.test(code)) throw new Error("无法识别这份雾港存档。");
  const shop = { turns: 0, parts: 0, lamps: 0, promised: false, deliveries: 0, beacons: 0 };
  for (const move of code.slice(FORMAT.length)) {
    if (move === "s") shop.parts += shop.turns % 4 === 0 ? 3 : 2;
    else if (move === "r" && shop.parts >= 2) { shop.parts -= 2; shop.lamps++; }
    else if (move === "p" && !shop.promised) shop.promised = true;
    else if (move === "d" && shop.promised && shop.lamps > 0) {
      shop.lamps--; shop.promised = false; shop.deliveries++; shop.parts++;
    } else if (move === "b" && shop.lamps > 0 && shop.deliveries > shop.beacons) {
      shop.lamps--; shop.beacons++;
    } else throw new Error("这一步与修理铺的库存或当前约定不符，请重新检查存档。");
    shop.turns++;
  }
  return shop;
}

function label(v) {
  return { title: "雾港修理铺", turns: restore(v.code).turns };
}

function view(v) {
  const shop = restore(v.code);
  const moves = [];
  if (!v.paused && shop.turns < 4096) {
    moves.push("salvage");
    if (shop.parts >= 2) moves.push("repair");
    if (!shop.promised) moves.push("promise");
    if (shop.promised && shop.lamps > 0) moves.push("deliver");
    if (shop.lamps > 0 && shop.deliveries > shop.beacons) moves.push("beacon");
  }
  return { id: v.id, paused: v.paused, shop, moves,
    scene: WEATHER[shop.turns % WEATHER.length],
    clue: shop.beacons ? CLUES[(shop.beacons - 1) % CLUES.length] : null,
    guidance: "仅限雾港的虚构剧情。每步等玩家选择。承诺只存在存档中，不产生真实任务、提醒或个人偏好。" };
}

function create(request) {
  const code = request.action === "open" ? FORMAT : request.code;
  restore(code);
  return { code, paused: request.action === "import" };
}

function change(v, request) {
  if (request.action !== "play" || typeof request.move !== "string" ||
      !Object.prototype.hasOwnProperty.call(MOVES, request.move)) throw new Error("请使用玩家明确选择的一步。");
  const code = v.code + MOVES[request.move];
  restore(code);
  v.code = code;
}

async function workshop(store, request) {
  return record(store, request, "fiction", {
    open: [], read: [], export: [], import: ["code"], play: ["version", "move"],
    pause: ["version"], resume: ["version"], erase: ["version"],
  }, { creates: ["open", "import"], create, change, label, view, export: v => {
    restore(v.code);
    return v.code;
  } });
}

module.exports = { workshop };
