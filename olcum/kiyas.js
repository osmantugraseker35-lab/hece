const fib = (n) => (n < 2 ? n : fib(n - 1) + fib(n - 2));

function elek(n) {
  const asal = new Array(n + 1).fill(true);
  let adet = 0;
  for (let i = 2; i <= n; i++) {
    if (!asal[i]) continue;
    adet++;
    for (let j = i * i; j <= n; j += i) asal[j] = false;
  }
  return adet;
}

function sozluk(adet) {
  const s = new Map();
  let x = 1;
  for (let i = 0; i < adet; i++) {
    x = (x * 48271) % 2147483647;
    const k = x % 200000;
    s.set(k, (s.get(k) ?? 0) + 1);
  }
  let enCok = 0;
  for (const v of s.values()) enCok = Math.max(enCok, v);
  return s.size * 1000 + enCok;
}

const [is, n] = { fib: [fib, 38], elek: [elek, 20000000], sozluk: [sozluk, 5000000] }[process.argv[2]];
const bas = performance.now();
const sonuc = is(n);
console.log(sonuc, Math.round(performance.now() - bas));
