<script module>
  const fit = (s, n) => (s.length > n ? s.slice(0, n - 1) + "…" : s);
</script>

<script>
  let { p, code, title, number, context } = $props();
  const date = (t) => new Date(t).toLocaleDateString("ru-RU");
</script>

<rect width="800" height="555" fill="#ffffeb" />
<g fill="none" stroke="#000" stroke-width=".65">
  <rect x=".35" y=".35" width="799.3" height="554.3" />
  <path
    d="M0 66.6H800M0 510.6H800M133.33 0V66.6M400 0V66.6M416.65 0V66.6M551 0V66.6M686 0V66.6M400 16.65H686M400 33.3H551M400 49.95H551M160 510.6V555M640 510.6V555"
  />
</g>
<rect x="400" width="16.65" height="16.65" />
<g font-family="Tahoma,Arial" font-size="9.3" fill="black">
  <text x="4" y="14">ИСПОЛЬЗУЕТСЯ В:</text>
  <text x="67" y="42" text-anchor="middle">{fit(p.meta[3], 22)}</text>
  <text x="135" y="14">АВТОР: {fit(p.meta[0], 26)}</text>
  <text x="135" y="31">ПРОЕКТ:</text>
  <text x="239" text-anchor="middle" y="31">{fit(p.meta[1], 23)}</text>
  <text x="135" y="64">ЗАМЕЧАНИЯ: 1 2 3 4 5 6 7 8 9 10</text>
  <text x="306" y="14">ДАТА:</text><text x="306" y="31">РЕВИЗИЯ:</text>
  <text x="399" text-anchor="end" y="14">{date(p.date)}</text><text
    x="399"
    text-anchor="end"
    y="31"
  >
    {date(p.updated || p.date)}
  </text>
  {#each ["РАЗРАБАТЫВАЕТСЯ", "ЧЕРНОВИК", "РЕКОМЕНДОВАНО", "ПУБЛИКАЦИЯ"] as s, i}<text
      x="418"
      y={14 + i * 16.65}
    >
      {s}
    </text>{/each}
  <text x="552" y="14">ЧИТАТЕЛЬ</text><text x="685" text-anchor="end" y="14">
    ДАТА
  </text>
  <text x="689" y="14">КОНТЕКСТ:</text>
  {#if !context}<text x="743" y="39" text-anchor="middle">ВЕРХ</text>
  {:else}
    {#each context.blocks as b}<rect
        x={691 + b.x * 0.128}
        y={16 + b.y * 0.107}
        width={b.w * 0.128}
        height={b.h * 0.107}
        fill={b.id === p.current ? "black" : "none"}
        stroke="black"
        stroke-width=".6"
      />{/each}
  {/if}
  <text x="4" y="528">Ветка: {code}</text><text x="164" y="528">Название:</text>
  <text x="425" text-anchor="middle" y="538">{fit(title, 76)}</text><text
    x="644"
    y="528"
  >
    Номер: {number}
  </text>
</g>
