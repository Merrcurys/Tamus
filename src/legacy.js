// Ramus v1 kept the whole page in one little-endian stream. XML hex
// stores signed Java bytes shifted by 128. Ordinates are shared per page.
export function legacyPage(hex, points, props) {
  const bytes = Uint8Array.from(
    hex.match(/../g) || [],
    (s) => parseInt(s, 16) ^ 128,
  );
  const data = new DataView(bytes.buffer);
  let offset = 0;
  const byte = () => data.getUint8(offset++);
  const int = () => data.getInt32((offset += 4) - 4, true);
  const double = () => data.getFloat64((offset += 8) - 8, true);
  function globalId() {
    const type = int();
    if (type === 0) return int();
    if (type === 1) return Number(data.getBigInt64((offset += 8) - 8, true));
    return -1;
  }
  if (int() !== 1) return;
  const pool = [];
  function ordinate() {
    if (!byte()) return pool[int()];
    int();
    const value = double();
    pool.push(value);
    return value;
  }
  const count = int();
  for (let n = 0; n < count; n++) {
    for (let j = 0; j < 2; j++) {
      const len = int();
      if (len > 0) offset += len;
    }
    const leader = byte(),
      length = int(),
      list = [];
    for (let i = 0; i < length; i++) {
      list.push({
        POSITION: i,
        X_POSITION: ordinate(),
        Y_POSITION: ordinate(),
      });
      int();
      int();
      if (globalId() >= 0) int();
    }
    const id = String(globalId());
    if (
      list.every(
        (pt) =>
          Number.isFinite(pt.X_POSITION) && Number.isFinite(pt.Y_POSITION),
      )
    )
      points.set(id, list);
    if (!byte()) {
      props.set(id, {
        TEXT_X: double(),
        TEXT_Y: double(),
        TEXT_WIDTH: double(),
        TEXT_HIEGHT: double(),
        SHOW_TEXT: 1,
      });
      byte();
      if (leader) double();
    } else props.set(id, { SHOW_TEXT: 0 });
  }
}
