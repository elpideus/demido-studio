"""Made-up words, people and files for the demo (core/dev/demo/README.md). Nothing here is about a real person,
company or number: phone numbers are in the 555-01xx range, addresses at example.org, and the pictures are
drawn here."""
import io
import math
import random
import struct
import wave
import zipfile
import zlib
from pathlib import Path

# ---------------------------------------------------------------- people and places

PEOPLE = [
    "Amara Okafor", "Björn Lindqvist", "Chiara Conti", "Dimitris Παπαδόπουλος", "李伟", "佐藤 陽翔", "Priya Nair",
    "عمر الحداد", "Анна Петрова", "김지우", "Thandiwe Dlamini", "Mateo Quispe", "Noor Al-Amin", "Ngô Thị Lan",
    "Ethan Cohen", "דוד לוי", "สมชาย ใจดี", "Zsófia Tóth", "Kwame Mensah", "Sofía Ramírez", "Lars Eriksen",
    "Aisha Bello", "Giulia Ferri", "Tomasz Wiśniewski", "Meera Iyer", "Yusuf Demir", "Ingrid Haugen", "Rafael Sousa",
    "Hana Nováková", "Sipho Khumalo", "Elif Kaya", "Niamh O'Brien", "Kenji Watanabe", "Fatima Zahra Idrissi",
    "Mikko Virtanen", "Rosa Mamani", "Tariq Aziz", "Olena Koval", "Chidi Eze", "Margaux Petit",
]
GROUPS = [
    "Allotment volunteers 🌱", "Tuesday five-a-side", "Flat 4 · bills and bins", "Community choir", "Lisbon trip 2027",
    "Book club: the long ones", "Repair café", "Family", "Neighbours of Linden Row", "Night sky watchers 🔭",
    "Sourdough support", "Italian conversation hour", "Bike kitchen", "School run rota", "Climbing Thursdays",
    "Old Quarter market stall", "Heron survey team", "Board games at Sam's", "Orchard pruning day", "Film photography",
]
CHANNELS = [
    "Linden Row notices", "The Slow Gardener", "Trail conditions", "Library events", "Second-hand bikes",
    "Aurora alerts", "Community kitchen menu", "Ferry times",
]
SERVERS = [
    ("Makers' Shed", ["general", "show-and-tell", "3d-printing", "electronics", "off-topic"]),
    ("Night Sky Club", ["general", "tonight", "astrophotography", "gear"]),
    ("Language Exchange", ["welcome", "italiano", "日本語", "español", "practice-room"]),
    ("Allotment Planners", ["general", "seed-swap", "pests", "harvest"]),
]

LINES = [
    "Are we still on for Saturday morning?", "I can bring the folding table.", "Running ten minutes late, sorry!",
    "That photo is wonderful 😍", "Did anyone find a blue water bottle?", "The seeds arrived this morning.",
    "Let's say half past six at the usual place.", "I've added it to the shared list.", "Thank you so much for yesterday",
    "Could someone lend me a ladder?", "The bus is diverted, go via Mill Lane.", "I'll make the soup, can you do bread?",
    "Rain forecast after three, so early is better.", "Voted! Thursday works for me.", "Has the key been returned?",
    "Ha, I was just about to say the same.", "Sending the map now.", "No worries at all, next week then.",
    "The kettle in the hall is broken again.", "Who has the receipts from the market?", "Count me in 🙋",
    "Grazie mille, ci vediamo domani!", "明日の朝は早めに来られますか？", "¡Qué buena idea! Yo llevo las sillas.",
    "Спасибо, всё получил.", "شكرًا جزيلًا، أراكم غدًا", "Danke dir, bis Samstag!", "Obrigada! Até já.",
    "I measured it: 1.82 m, so it fits.", "The tomatoes are finally turning red.", "Draft agenda attached, comments welcome.",
    "Can you read this over before I send it?", "Back online. What did I miss?", "Lost the signal on the ferry.",
]
LONG_LINE = ("Here is the whole plan for the weekend so nobody has to scroll: we meet at the gate at nine, unload the "
             "compost, split into two teams, one mends the fence by the pond while the other sows the beans, and at "
             "half past twelve there is soup in the shed. Bring gloves, a mug, and a layer for when the wind turns.")

EMOJI = ["👍", "❤️", "😂", "😮", "🙏", "🎉", "🌱", "🔥"]

# ---------------------------------------------------------------- strings that break layouts

LONG_NOSPACE = "DonaudampfschifffahrtsgesellschaftskapitänsmützenaufbewahrungsschrankschlüsselanhängerbeschriftungsvorlagenentwurfsordnerX"
LONG_120 = "The extraordinarily long name of a committee that meets about meetings and keeps minutes about the minutes it keeps, sir"
AWKWARD = [
    "A", LONG_120, LONG_NOSPACE, "🌱🔭🚲🍞🎶🧵🪴🛠️🧩🗺️🌊🦆", "مجموعة المتطوعين في الحديقة المجتمعية لشارع الزيزفون",
    "קבוצת המתנדבים של הגינה הקהילתית", "コミュニティガーデンのボランティアの皆さんへのお知らせと今後の予定について",
    "ชุมชนอาสาสมัครสวนผักและตลาดนัดวันเสาร์ที่ไม่มีการเว้นวรรคเลยแม้แต่น้อย", "Z̸̢̛a̷̡͝l̶̨̕g̵̢͠o̴̧͘ ć̶o̵m̴b̷i̸n̵i̸n̷g̶ marks",
    "trailing   double   spaces   ", "<b>not bold</b> & \"quotes\" 'and' \\backslashes\\", "1234567890123456789012345678901234567890",
]

# ---------------------------------------------------------------- pictures, sound and documents

def _png(width, height, pixel):
    raw = bytearray()
    for y in range(height):
        raw.append(0)
        for x in range(width):
            raw += bytes(pixel(x, y))
    chunk = lambda tag, data: struct.pack(">I", len(data)) + tag + data + struct.pack(">I", zlib.crc32(tag + data))
    head = struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", head) + chunk(b"IDAT", zlib.compress(bytes(raw), 6)) + chunk(b"IEND", b"")


def scene(width, height, seed):
    """A drawn landscape: sky, a sun and two rows of hills, in colours from the seed."""
    r = random.Random(seed)
    skies = [((246, 182, 133), (255, 228, 196)), ((120, 170, 220), (214, 234, 248)), ((64, 60, 120), (214, 140, 150)), ((150, 200, 190), (240, 240, 220))]
    top, low = skies[r.randrange(len(skies))]
    hill = [(70, 110, 80), (140, 100, 70), (80, 90, 130), (110, 130, 60)][r.randrange(4)]
    sun_x, sun_y, sun_r = r.uniform(.15, .85) * width, r.uniform(.15, .4) * height, min(width, height) * .09
    waves = [(r.uniform(1, 3), r.uniform(0, 6), r.uniform(.05, .1), base) for base in (.62, .76)]

    def pixel(x, y):
        for n, (f, p, a, base) in reversed(list(enumerate(waves))):
            if y > height * (base + a * math.sin(x / width * f * math.pi * 2 + p)):
                shade = 1 - n * .25
                return [int(c * shade) for c in hill]
        if (x - sun_x) ** 2 + (y - sun_y) ** 2 < sun_r ** 2:
            return (255, 238, 190)
        t = y / height
        return [int(a + (b - a) * t) for a, b in zip(top, low)]

    return _png(width, height, pixel)


def face(seed, size=96):
    """A profile picture: two shapes on a colour."""
    r = random.Random(seed)
    ground = (r.randrange(40, 200), r.randrange(40, 200), r.randrange(60, 220))
    skin = (240, 220, 200)

    def pixel(x, y):
        head = (x - size / 2) ** 2 + (y - size * .4) ** 2 < (size * .2) ** 2
        body = (x - size / 2) ** 2 + (y - size * 1.05) ** 2 < (size * .42) ** 2
        return skin if head or body else ground

    return _png(size, size, pixel)


def voice(seconds, seed=1):
    """A soft warble, so that a voice message really plays."""
    r, rate, out = random.Random(seed), 8000, io.BytesIO()
    with wave.open(out, "wb") as w:
        w.setnchannels(1)
        w.setsampwidth(2)
        w.setframerate(rate)
        pitch = r.uniform(180, 300)
        w.writeframes(b"".join(struct.pack("<h", int(3500 * math.sin(2 * math.pi * pitch * i / rate) * abs(math.sin(i / rate * 5)))) for i in range(rate * seconds)))
    return out.getvalue()


def pdf(title, lines):
    text = "BT /F1 18 Tf 60 780 Td (%s) Tj /F1 11 Tf 0 -30 Td " % _pdf_text(title)
    text += " ".join("(%s) Tj 0 -16 Td" % _pdf_text(line) for line in lines) + " ET"
    objs = [
        "<< /Type /Catalog /Pages 2 0 R >>", "<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Resources << /Font << /F1 4 0 R >> >> /Contents 5 0 R >>",
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>",
        f"<< /Length {len(text)} >>\nstream\n{text}\nendstream",
    ]
    out, at = bytearray(b"%PDF-1.4\n"), []
    for n, body in enumerate(objs, 1):
        at.append(len(out))
        out += f"{n} 0 obj\n{body}\nendobj\n".encode("latin-1")
    table = len(out)
    out += f"xref\n0 {len(objs) + 1}\n0000000000 65535 f \n".encode() + b"".join(f"{a:010d} 00000 n \n".encode() for a in at)
    out += f"trailer\n<< /Size {len(objs) + 1} /Root 1 0 R >>\nstartxref\n{table}\n%%EOF\n".encode()
    return bytes(out)


def _pdf_text(s):
    return s.encode("latin-1", "replace").decode("latin-1").replace("\\", "\\\\").replace("(", "\\(").replace(")", "\\)")


def _zip(files):
    out = io.BytesIO()
    with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as z:
        for name, text in files.items():
            z.writestr(name, text)
    return out.getvalue()


def _x(s):
    return str(s).replace("&", "&amp;").replace("<", "&lt;").replace(">", "&gt;")


def xlsx(rows):
    cells = lambda r, row: "".join(
        f'<c r="{chr(65 + i)}{r}"><v>{v}</v></c>' if isinstance(v, (int, float)) else f'<c r="{chr(65 + i)}{r}" t="inlineStr"><is><t>{_x(v)}</t></is></c>'
        for i, v in enumerate(row))
    sheet = "".join(f'<row r="{r}">{cells(r, row)}</row>' for r, row in enumerate(rows, 1))
    main = "http://schemas.openxmlformats.org/spreadsheetml/2006/main"
    rel = "http://schemas.openxmlformats.org/officeDocument/2006/relationships"
    return _zip({
        "[Content_Types].xml": '<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/></Types>',
        "_rels/.rels": f'<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{rel}/officeDocument" Target="xl/workbook.xml"/></Relationships>',
        "xl/workbook.xml": f'<workbook xmlns="{main}" xmlns:r="{rel}"><sheets><sheet name="Seeds" sheetId="1" r:id="rId1"/></sheets></workbook>',
        "xl/_rels/workbook.xml.rels": f'<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{rel}/worksheet" Target="worksheets/sheet1.xml"/></Relationships>',
        "xl/worksheets/sheet1.xml": f'<worksheet xmlns="{main}"><sheetData>{sheet}</sheetData></worksheet>',
    })


def docx(paragraphs):
    body = "".join(f"<w:p><w:r><w:t xml:space=\"preserve\">{_x(p)}</w:t></w:r></w:p>" for p in paragraphs)
    w = "http://schemas.openxmlformats.org/wordprocessingml/2006/main"
    return _zip({
        "[Content_Types].xml": '<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>',
        "_rels/.rels": '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>',
        "word/document.xml": f'<w:document xmlns:w="{w}"><w:body>{body}</w:body></w:document>',
    })


def gguf_head(arch, basename, size_label, finetune, *more):
    """The beginning of a model file: what it says of itself."""
    text = lambda s: struct.pack("<Q", len(s.encode())) + s.encode()
    pairs = [("general.architecture", arch), ("general.basename", basename), ("general.size_label", size_label), ("general.finetune", finetune), *more]
    return b"GGUF" + struct.pack("<IQQ", 3, 0, len(pairs)) + b"".join(text(k) + struct.pack("<I", 8) + text(v) for k, v in pairs)


def gguf(path, arch, basename, size_label, finetune, bytes_long):
    """A model file that is only its header, as long as a real one but sparse: listed, never loaded."""
    head = gguf_head(arch, basename, size_label, finetune)
    Path(path).parent.mkdir(parents=True, exist_ok=True)
    with open(path, "wb") as f:
        f.write(head)
        f.truncate(bytes_long)


SVG_BADGE = """<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 240 160"><rect width="240" height="160" rx="16" fill="#1f3a34"/>
<circle cx="70" cy="70" r="34" fill="#f2c14e"/><path d="M0 130 Q60 90 120 130 T240 118 V160 H0Z" fill="#4f7d5c"/>
<text x="130" y="60" font-family="sans-serif" font-size="18" fill="#fff">Orchard day</text></svg>
"""
