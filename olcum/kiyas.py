import sys
import time


def fib(n):
    return n if n < 2 else fib(n - 1) + fib(n - 2)


def elek(n):
    asal = [True] * (n + 1)
    adet = 0
    for i in range(2, n + 1):
        if asal[i]:
            adet += 1
            for j in range(i * i, n + 1, i):
                asal[j] = False
    return adet


def sozluk(adet):
    s = {}
    x = 1
    for _ in range(adet):
        x = x * 48271 % 2147483647
        k = x % 200000
        s[k] = s.get(k, 0) + 1
    return len(s) * 1000 + max(s.values())


iş, n = {"fib": (fib, 38), "elek": (elek, 20000000), "sozluk": (sozluk, 5000000)}[sys.argv[1]]
baş = time.perf_counter()
sonuç = iş(n)
print(sonuç, round((time.perf_counter() - baş) * 1000))
