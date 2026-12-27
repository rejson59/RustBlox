# Jak to działa — od instalacji do gry (prosto)

Ten plik jest dla kogoś, kto nie chce czytać kodu. Wszystko poniżej to jedna ścieżka: od zera do
gry w Robloxie, uruchomionej przez RustBloxa.

---

## 0. Co to właściwie jest, w dwóch zdaniach

RustBlox to **program w terminalu**, który wygląda jak strona główna Robloxa: zakładki, kafelki z
grami, znajomi, profil. Kiedy klikniesz w grę, RustBlox **przekazuje ją oryginalnemu klientowi
Robloxa**, który jest już zainstalowany na Twoim komputerze — i to on uruchamia właściwą grę.

Czyli: RustBlox to **pilot**, a nie sama gra. Grę uruchamia Roblox.

---

## 1. Instalacja

Potrzebujesz dwóch rzeczy: Rusta i tego repozytorium.

```bash
# 1. Rust (jednorazowo)
#    Windows/macOS/Linux: wejdź na https://rustup.rs i wykonaj polecenie, które tam jest.

# 2. Pobierz kod i zbuduj
git clone https://github.com/rejson59/RustBlox
cd RustBlox
cargo build --release
```

Budowanie trwa kilka minut i nie wymaga internetu poza pobraniem Rusta — projekt nie ma żadnych
zależności.

> **Uczciwie:** ten kod nie był jeszcze nigdy skompilowany (powstał w środowisku bez kompilatora
> Rusta). Jeśli `cargo build` pokaże błąd, to znaczy, że trzeba go poprawić — wklej treść błędu,
> to jest dokładnie ten etap, na którym takie rzeczy się wyłapuje.

---

## 2. Pierwsze uruchomienie

```bash
./target/release/rustblox-client
```

(Windows: `target\release\rustblox-client.exe`)

Zobaczysz **kartę powitalną**: co to jest i sześć klawiszy. Naciśnij `Enter` — karta znika i już
nigdy nie wraca. Od tej pory witasz się od razu ze stroną główną.

Jeśli chcesz od razu obejrzeć przykładową planszę 3D:

```bash
./target/release/rustblox-client --place examples/showcase.rbxlx
```

---

## 3. Co widzisz na ekranie

```
 ▐ RustBlox  Home   Discover   Avatar   Friends   Profile      ← zakładki
 ─────────────────────────────────────────────────────────────
 Welcome back, …                        ← górna część strony
 Continue ────────── 2 on this machine   ← Twoje pliki .rbxlx z dysku
  ▸ baseplate   12 parts · 60 triangles · examples/baseplate.rbxlx
 Recently played in Roblox ───── 3 games  ← gry, które uruchomiłeś (Enter = zagraj znowu)
  ▸ Island                  ▶ play · place 920587237
 Popular right now ─ 24 experiences      ← kafelki z grami (ikony są prawdziwe)
  ╭────────╮ ╭────────╮ ╭────────╮
  ╰────────╯ ╰────────╯ ╰────────╯
 Friends online ───── 87 total
  ─────────────────────────────────────────────────────────────
  Enter/p play · o website · ↑↓ server · s servers · q back   ← podpowiedzi
  status: 2 places on this machine                            ← co się właśnie stało
```

Klawisze, które wystarczą (reszta jest pod `?`):

| Klawisz | Co robi |
|---|---|
| `Tab` albo `1`–`5` | następna zakładka / skok do konkretnej |
| `↑ ↓ ← →` | poruszanie się po kafelkach i wierszach |
| `Enter` | otwórz grę / miejsce / znajomego |
| `p` | zagraj (przekaż do prawdziwego Robloxa) |
| `/` | szukaj |
| `[` / `]` | inna kolejność listy gier (popularne, najczęściej odwiedzane, …) |
| `b` | sklep z avatarami (`h` / `l` zmienia kategorię, `Enter` otwiera przedmiot na stronie) |
| `,` | ustawienia: obrazki, cieniowanie, tekstura, komenda do otwierania Robloxa |
| `?` | wszystkie klawisze, `q` = wstecz |
| **mysz** | klik w zakładkę / kafelek / serwer / **▶ PLAY**, kółko przewija zaznaczenie |

---

## 4. Jak zagrać — cztery kroki

1. `Enter` na kafelku gry → otwiera się **strona gry**: ikona, twórca, liczba graczy, opis i lista
   serwerów.
2. (opcjonalnie) `↑`/`↓` → wybierasz konkretny serwer z listy.
3. `Enter` albo `p` → na ekranie jest duży przycisk **▶ PLAY**; RustBlox buduje link
   `roblox://experiences/start?placeId=…&gameInstanceId=…` i przekazuje go systemowi.
4. System otwiera **oryginalny Roblox Player** — ten, który masz zainstalowany — i wchodzi nim
   prosto do tej gry. Dalej wszystko dzieje się już w Robloxie: logowanie, ładowanie, gra.

Jeśli coś nie zadziała:

* **„no roblox:// handler"** — system nie wie, czym otwierać linki Robloxa. Zainstaluj klienta
  Robloxa (Windows/macOS) albo wskaż program ręcznie: `--player sober` (Linux: Sober albo Vinegar).
* **Chcesz tylko zobaczyć, co by się uruchomiło?** `--no-launch` — wypisze komendę zamiast ją
  wykonywać.
* **Chcesz stronę gry w przeglądarce?** `o` na stronie gry (zakupy, ustawienia, czat — cała strona
  roblox.com, nieruszona).

---

## 5. Logowanie (opcjonalne)

Bez logowania widzisz gry, kafelki i swoje pliki z dysku. Zalogowanie dodaje Twoje konto, avatar
i znajomych.

Roblox loguje przez ciasteczko, nie hasło. RustBlox **nigdy nie prosi o hasło**:

```bash
# 1. Zaloguj się na roblox.com w przeglądarce.
# 2. Skopiuj ciasteczko .ROBLOSECURITY (narzędzia deweloperskie → Cookies).
# 3. Uruchom klienta z nim:
ROBLOSECURITY="wklejone-ciasteczko" ./target/release/rustblox-client
# albo:
./target/release/rustblox-client --cookie "wklejone-ciasteczko"
```

---

## 6. Co się dzieje pod maską (w czterech punktach)

1. RustBlox pyta **te same publiczne adresy API, których używa strona roblox.com**: listę gier,
   ikony, avatary, znajomych, serwery. To zwykłe HTTPS, bez żadnych sztuczek.
2. Rysuje wynik **w terminalu**: tekst, kolor, a ikony jako dwa piksele na znak (dlatego są
   „pikselowate", ale prawdziwe).
3. Kiedy klikasz grę, buduje **link**, którego używa przycisk „Join" na stronie. Uruchomione gry
   zapamiętuje na stronie głównej („Recently played"), razem z ich numerem place — dzięki temu
   następne uruchomienie jest natychmiastowe, bez pytania API.
4. System otwiera ten link **oryginalnym klientem Robloxa**. RustBlox nie uczestniczy w grze — on
   tylko ją podaje.

RustBlox **nie** podszywa się pod Robloxa, nie patchuje go, nie zagląda do jego plików i nie
przechwytuje jego ruchu.

---

## 7. Czego nie zrobi (żeby nie było rozczarowania)

* **Nie uruchomi gry w swoim własnym okienku.** Sesja gry to zamknięty, szyfrowany protokół —
  dlatego grę uruchamia oryginalny klient, a nie RustBlox.
* **Nie przyspieszy gry w środku.** Klatki w grze to Roblox; my możemy przyspieszyć tylko własne
  okno (i to robimy: nic nie jest parsowane przed pierwszą klatką, bezczynny klient nie rysuje
  niczego).
* **Nie zapisze hasła.** Tylko ciasteczko, jeśli sam je podasz.

---

## 7a. Wersja w prawdziwym oknie

Terminal to jedna wersja programu. Druga to **zwykłe okno** z tym samym widokiem 3D — czyli
miejsce, które widzisz, tylko w pikselach, zamiast znaków `▀`.

```console
cargo run -p rustblox-window --features window -- examples/showcase.rbxlx
```

Sterowanie: przytrzymaj **lewy przycisk myszy** i ruszaj, żeby się rozglądać; **kółko** przybliża;
**W A S D** chodzi po mapie, **Q**/**E** w dół i w górę, **R** ustawia widok od nowa, **T** włącza
szachownicę (teksturę), **L** cieniowanie, **Esc** zamyka.

Obraz jest lepszy niż w terminalu, bo okno może sobie na to pozwolić: każda klatka powstaje
w podwójnej rozdzielczości i jest uśredniana 2×2 (koniec z „schodkami” na krawędziach), światło
bierze się z góry i z dołu (dach jest jaśniejszy niż spód), a dalekość blednie w stronę koloru
nieba. Na wierzchu jest mały panel: nazwa miejsca i liczba części w lewym górnym rogu, licznik
klatek na sekundę w prawym, celownik na środku i skróty klawiszy na dole. Napisy rysuje wbudowana
czcionka 5×7 — żadnych plików z fontami, żadnych nowych bibliotek.

Ważna rzecz: okno nie ma własnego „ładnego” oświetlenia na sztywno. Każde miejsce ma w pliku
ustawienia światła (`Lighting`), a my je czytamy — **godzina** decyduje, gdzie jest słońce i jakiego
jest koloru (południe: prawie białe, zachód: pomarańczowe, noc: zimna poświata), niebo zmienia się
razem z nią, `Brightness`/`OutdoorAmbient` mówią, jak ciemne są cienie, a `FogEnd` — jak daleko
widać. Miejsce ustawione na 21:00 wygląda więc jak noc, a nie jak to samo miejsce w południe.
Godzinę widać też w panelu, obok liczby części.

Kule i walce są teraz gładkie, a nie „kanciaste”: każdy trójkąt pamięta prawdziwy kierunek, w którą
stronę patrzy dana część bryły (dla kuli — promień kuli), więc światło rozkłada się po niej płynnie.
Pudełka wyglądają dokładnie tak samo jak wcześniej.

To samo światło czyta terminal i eksport do PNG, więc oba widoki zgodnie mówią, która jest godzina
(w terminalu nie ma tylko cieni i tarczy słońca — tam rysujemy znaki, nie piksele).

Materiały też nie są ignorowane tam, gdzie zmieniają wygląd: **Neon** świeci sam z siebie (o północy
jest jasny, a nie szary jak ściana obok), a **Glass** i wszystko z przezroczystością pomiędzy 0 a 1
jest mieszane z tym, co jest za nim — szyba wygląda jak szyba, nie jak pomalowana ściana.

Niebo też nie jest już tylko gradientem: słońce stoi w nim tam, gdzie postawiła je godzina w pliku
miejsca — tarcza z poświatą dookoła, a po zachodzie znika.

Lampy też są czytane: każdy `PointLight`, `SpotLight` i `SurfaceLight` w pliku miejsca staje się
światłem w środku swojej części — dlatego nocne miejsce jest oświetlone własnymi latarniami, a nie
czernią. To przybliżenie (lampa to punkt, a reflektor świeci we wszystkie strony, nie w stożek), ale
część przy latarni jest ciepła, a część po drugiej stronie ulicy nie — i to właśnie widać.

Doszły też **cienie**: okno liczy raz na klatkę, jak scenę widzi słońce, i każde miejsce na ekranie
pyta, czy słońce do niego dociera — dzięki temu dach przyciemnia podłogę pod sobą, a słupek rzuca
cień w stronę przeciwną do słońca. W nocy cieni nie ma, bo nie ma słońca.

Wszystko to kosztuje piksele, więc podczas obracania i chodzenia okno rysuje **w połowie
rozdzielczości**, a pełny, ostry obraz pojawia się w momencie, gdy puścisz mysz. To ten sam trik,
którego używają gry: ruch ma być płynny, nieruchomy kadr ma być ładny.

Czego to okno nie zrobi: nie będzie **identyczne** z oknem oficjalnego klienta Robloxa — tamten
rysuje siatki, teren i postacie swoim własnym, zamkniętym programem. My rysujemy te same pliki
miejsc i te same kształty, własnym rendererem. To jedyna uczciwa odpowiedź: podobne, ale nie
skopiowane.

## 8. Gdzie są ustawienia

`~/.config/rustblox/client.conf` (Windows: `%APPDATA%\RustBlox\client.conf`). To, czy karta
powitalna została zamknięta, która zakładka była otwarta, jaka komenda `--player` była użyta, gry,
które uruchomiłeś (półka „Recently played"), oraz trzy przełączniki z ekranu ustawień: obrazki,
cieniowanie i tekstura.
Zwykły plik tekstowy — można skasować. `--no-config` go ignoruje.

Wszystko to da się zmienić **bez edytowania pliku**: naciśnij `,` (przecinek) — otworzy się ekran
ustawień. Strzałkami wybierasz wiersz, `Enter` albo `Spacja` go zmienia, a plik zapisuje się od
razu, więc zamknięcie okna niczego nie cofa.

---

## 9. Ściągawka wszystkich flag

```console
--place <plik>     otwórz plik .rbxlx/.rbxl od razu w widoku 3D
--cookie <wartość> ciasteczko .ROBLOSECURITY (albo zmienna ROBLOSECURITY)
--page <nazwa>     home, discover, avatar, friends, profile, game, user, help,
                   settings, shop, place
--universe <id>    które doświadczenie pokazać na stronie gry
--user <id>        kogo pokazać na stronie gracza
--player <komenda> czym otwierać linki roblox:// (np. sober)
--no-launch        nie uruchamiaj playera, tylko wypisz komendę
--no-prewarm       nie rozgrzewaj plików playera przy starcie
--offline          bez sieci
--no-config        ignoruj zapisane ustawienia
--still --columns --rows   jedna klatka jako tekst (do zrzutów i CI)
```
