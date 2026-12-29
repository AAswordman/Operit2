const test = require("node:test");
const assert = require("node:assert/strict");
const { default: render } = require("../dist/rings.ui.js");

test("the packaged entry registers a matching owned surface and screen", () => {
  const manifest = require("../manifest.json");
  const events = [];
  global.ToolPkg = {
    registerUiRoute: route => events.push(route),
    registerNavigationEntry: entry => events.push(entry),
  };
  try {
    assert.equal(require("../" + manifest.main).registerToolPkg(), true);
    assert.equal(events.length, 2);
    assert.equal(events[0].runtime, "compose_dsl");
    assert.equal(events[0].screen, render);
    assert.equal(events[0].route, "toolpkg:" + manifest.toolpkg_id + ":ui:rings");
    assert.equal(events[1].route, events[0].route);
    assert.equal(events[1].surface, "moss_memory_view");
  } finally {
    delete global.ToolPkg;
  }
});

function host(landscape) {
  const state = { landscape, locale: "zh",
    total: Object.values(landscape).reduce((sum, row) => row.count + sum, 0) };
  const UI = new Proxy({}, { get: (_, kind) => (props = {}, children = []) =>
    ({kind, props, children: Array.isArray(children) ? children : [children]}) });
  const Modifier = new Proxy({}, { get: () => () => Modifier });
  const ctx = { UI, Modifier, MaterialTheme: {colorScheme: {}},
    useState(key, initial) {
      if (!Object.hasOwn(state, key)) state[key] = initial;
      return [state[key], value => { state[key] = value; }];
    }
  };
  function elements() {
    function walk(node) { return [node, ...node.children.flatMap(walk)]; }
    return walk(render(ctx));
  }
  return {
    text: () => elements().filter(n => n.kind === "Text").map(n => n.props.text),
    ring: () => elements().find(n => n.kind === "Svg")?.props.source,
    click: label => elements().find(n => n.kind === "TextButton" && n.children[0].props.text === label).props.onClick(),
    state,
  };
}

test("the empty view and single category do not require message access", () => {
  const empty = host({});
  assert.equal(empty.ring(), undefined);
  assert.match(empty.text()[0], /第一条记忆/);
  const one = host({ human: {count: 2, last: 1700000000000} });
  assert.match(one.ring(), /<path/);
  assert.doesNotMatch(one.ring(), /NaN|Infinity/);
  assert.ok(one.text().includes("关于我"));
  one.state.locale = "en";
  assert.ok(one.text().includes("About me"));
});

test("sorting and expanding keep colors, proportions and input stable", () => {
  const categories = { human: {count: 8, last: 1}, skills: {count: 4, last: 2},
    life: {count: 3, last: 3}, preferences: {count: 2, last: 4}, projects: {count: 1, last: 5} };
  const snapshot = JSON.stringify(categories);
  const view = host(categories);
  const original = view.ring();
  assert.ok(view.text().includes("关于我") && !view.text().includes("项目"));
  view.click("按更新时间");
  assert.ok(view.text().includes("项目") && !view.text().includes("关于我"));
  view.click("全部分类");
  assert.ok(view.text().includes("关于我"));
  assert.equal(original, view.ring());
  assert.equal(JSON.stringify(categories), snapshot);
});
