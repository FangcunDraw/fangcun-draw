// Xiange: editable finishing marks, in page millimetres with y upwards.
// No drawing work is performed during installation.
const TraceDrawPlugin = {
  name: '弦格 Xiange',
  version: '1.0',
  description: '选区出稿 / Editable crop marks and a dimensioned proof',
  commands: [
    { name: '逐件单角线 / Each object', run() { xiange('each'); } },
    { name: '整组单角线 / Selection', run() { xiange('single'); } },
    { name: '角线和宽高校样 / Proof', run() { xiange('proof'); } },
    { name: '整组双角线 / Double marks', run() { xiange('double'); } },
  ],
};

function xiange(mode) {
  const status = text => __call('vg_status', {text});
  const selection = ActiveSelection;
  if (!selection.Count) return status('请先选中图形 / Select artwork first');
  if (ActiveDocument.EditingContents) {
    return status('请先退出裁剪框或符号编辑 / Finish editing contents first');
  }
  const proof = mode === 'proof', double = mode === 'double';
  if (proof) {
    const scale = ActiveDocument.DrawingScale;
    if (!Number.isFinite(scale)) return status('此版本无法核对绘图比例 / Drawing scale unavailable');
    if (Math.abs(scale - 1) > 1e-12) return status('校样需要 1:1 绘图比例 / Use a 1:1 drawing for proofs');
  }
  if (mode === 'each' && selection.Count > 50) {
    return status('请分批处理，每次最多 50 件 / Select up to 50 items per batch');
  }

  // Check parents separately from descendants: selecting a frame together
  // with a child must be rejected regardless of the order of selection.
  const page = ActivePage, layer = ActiveLayer, layers = new Map();
  function editableLayer(id) {
    if (id == null) return false;
    if (!layers.has(id)) {
      const l = __call('vg_layer', {layer: id});
      layers.set(id, l.page === page.id && !l.master && l.visible && !l.locked);
    }
    return layers.get(id);
  }
  if (!editableLayer(layer.id) || !__call('vg_layer', {layer: layer.id}).printable) {
    return status('请选择可编辑且可打印的图层 / Choose a printable, editable layer');
  }
  if (!xiangeEditable(selection.ids, editableLayer)) {
    return status('请选可编辑的原稿，避开标注、已有角线和框内对象 / Select editable artwork without marks');
  }

  // Use page-space bounds, including parent transforms, without line widths.
  const targets = mode === 'each' ? selection.ids.map(id => [id]) : [selection.ids];
  const boxes = targets.map(ids => __call('vg_bounds', {ids, outline: false}));
  const marks = [], labels = [];
  const pageLayers = page.Layers.ids.map(id => new Layer(id));
  const exists = name => pageLayers.some(l => l.Shapes.FindShape(name) !== null);
  for (const [i, box] of boxes.entries()) {
    const {x0, y0, x1, y1} = box;
    if (![x0, y0, x1, y1].every(v => Number.isFinite(v) && Math.abs(v) < 1e12 - 20)
        || x1 - x0 <= 1e-9 || y1 - y0 <= 1e-9) {
      return status('外框尺寸无效 / Check each artwork box');
    }
    // Two opposing single marks need 2 x (1 + 1.5) mm of clear space.
    if (boxes.slice(0, i).some(b => x0 < b.x1 + 5 && x1 > b.x0 - 5
        && y0 < b.y1 + 5 && y1 > b.y0 - 5)) {
      return status('逐件间距不足 5 mm，请改用整组角线 / Use selection marks for close objects');
    }

    // Track each leg by corner and direction, so switching from individual
    // to overall marks does not double-print their shared outer corners.
    const sides = xiangeLegs(box, 0);
    if (double) sides.push(...xiangeLegs(box, 3));
    for (const leg of sides) {
      const key = xiangeKey([leg.x, leg.y, leg.dx, leg.dy]);
      if (exists((double ? 'Xiange S ' : 'Xiange D ') + key)) {
        return status('请先撤销同位置的另一种角线 / Undo the other mark style first');
      }
      const name = (double ? 'Xiange D ' : 'Xiange S ') + key;
      if (!exists(name)) marks.push({leg, name});
    }
    if (proof) {
      const width = 'Xiange W ' + xiangeKey([x0, x1, y1]);
      const height = 'Xiange H ' + xiangeKey([y0, y1, x0]);
      if (!exists(width)) labels.push({name: width, horizontal: true});
      if (!exists(height)) labels.push({name: height, horizontal: false});
    }
  }
  if (!marks.length && !labels.length) {
    return status('已有同名标记，未重复添加 / Matching marks already present');
  }

  try {
    const gap = double ? 3 : 1, end = gap + (double ? 5 : 1.5);
    const black = Color.CMYK(0, 0, 0, 100);
    for (const {leg, name} of marks) {
      const {x, y, dx, dy} = leg;
      const line = layer.CreateLineSegment(x + dx * gap, y + dy * gap, x + dx * end, y + dy * end);
      line.Fill.ApplyNoFill();
      line.Outline.SetProperties(double ? 0.12 : 0.1, black);
      line.Name = name;
    }
    for (const {name, horizontal} of labels) xiangeProof(layer, boxes[0], name, horizontal);
  } finally {
    // Each Create call selects its result. Keep the originals selected.
    selection.CreateSelection();
  }
  status('弦格已添加出稿标记 / Xiange marks added');
}

function xiangeEditable(ids, editableLayer) {
  const checked = new Set(), ancestors = new Set(), pending = [];
  const allowed = s => s.visible && !s.locked && editableLayer(s.layer)
    && !s.effects.includes('trimmarks') && !/^Xiange [SDWH] /.test(s.name)
    && (s.kind !== 'group' || __call('dimension_style', {id: s.id}) == null);
  for (const id of ids) {
    const info = __call('vg_info', {id});
    let parent = info.parent;
    while (parent != null && !ancestors.has(parent)) {
      ancestors.add(parent);
      const group = __call('vg_info', {id: parent});
      if (!allowed(group) || group.frame != null) return false;
      parent = group.parent;
    }
    pending.push(info);
  }
  while (pending.length) {
    const info = pending.pop();
    if (checked.has(info.id)) continue;
    checked.add(info.id);
    if (!allowed(info)) return false;
    for (const child of info.children) pending.push(__call('vg_info', {id: child}));
    if (info.frame != null) {
      pending.push(__call('vg_info', {id: info.frame}));
      for (const child of info.contents) pending.push(__call('vg_info', {id: child}));
    }
  }
  return true;
}

// These names live on new objects only. Do not store state in the document
// settings, touch the source objects or delete anything the user edited.
function xiangeKey(numbers) {
  return numbers.map(n => Number(n.toFixed(4))).join(',');
}

function xiangeLegs(box, bleed) {
  const legs = [];
  for (const dx of [-1, 1]) {
    const x = dx < 0 ? box.x0 - bleed : box.x1 + bleed;
    for (const dy of [-1, 1]) {
      const y = dy < 0 ? box.y0 - bleed : box.y1 + bleed;
      legs.push({x, y, dx, dy: 0}, {x, y, dx: 0, dy});
    }
  }
  return legs;
}

function xiangeProof(layer, {x0, y0, x1, y1}, name, horizontal) {
  const size = Math.min(24, Math.max(8, Math.min(x1 - x0, y1 - y0) / 5));
  const offset = Math.max(12, 2 * size * 25.4 / 72);
  // Keep the extension lines 1 mm clear of the 2.5 mm corner marks.
  const style = {
    units: 'mm', show_units: true, precision: 2, fractional: false, feet_inches: false,
    prefix: '', suffix: '', text_size: size, extension_gap: 3.5,
  };
  const dimension = horizontal
    ? layer.CreateHorizontalDimension(x0, y1, x1, y1, x0 + (x1 - x0) / 2, y1 + offset)
    : layer.CreateVerticalDimension(x0, y0, x0, y1, x0 - offset, y0 + (y1 - y0) / 2);
  dimension.SetDimensionStyle(style);
  dimension.Name = name;
}
