# Hawk's MarkItDown runner (written next to Hawk's private Python by src-tauri/src/markitdown.rs).
#   python hawk_md.py <file or YouTube URL> <output folder>
#   python hawk_md.py --check-key            (checks HAWK_AI_PROVIDER / HAWK_AI_KEY with the AI, for free)
# Prints, one per line:  PROGRESS <0-100> <stage>   then   DONE <path of the .md>   or   ERROR <message>
# (MarkItDown converts in one go and does not say how far it is: the window shows a spinner and the stage.)
# Extras, when present: ffmpeg in .\ffmpeg (MP3 / M4A transcription), the user's AI key (image descriptions).
import os
import re
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
# before MarkItDown imports pydub, which looks for ffmpeg / ffprobe on the PATH once
os.environ["PATH"] = os.path.join(HERE, "ffmpeg") + os.pathsep + os.environ.get("PATH", "")

PROMPT = ("Descreva esta imagem em detalhes, em português do Brasil: o que aparece, textos visíveis (transcritos), "
          "pessoas, objetos, cores e o contexto. Responda só com a descrição.")


def progress(pct, msg=""):
    print(f"PROGRESS {int(pct)} {msg}", flush=True)


def safe_name(name):
    name = re.sub(r'[\\/:*?"<>|\r\n\t]+', " ", name).strip().strip(".")
    return (name or "documento")[:120]


def free_path(folder, base):
    path = os.path.join(folder, base + ".md")
    n = 2
    while os.path.exists(path):
        path = os.path.join(folder, f"{base} ({n}).md")
        n += 1
    return path


# ---------------------------------------------------------------- the user's AI (MarkItDown speaks the OpenAI client)

class _Completions:
    """client.chat.completions.create(model, messages) as MarkItDown calls it, answered by Claude"""

    def __init__(self, client):
        self.client = client

    def create(self, model, messages, **_):
        content = []
        for part in messages[0]["content"]:
            if part.get("type") == "text":
                content.append({"type": "text", "text": part["text"]})
            elif part.get("type") == "image_url":
                head, data = part["image_url"]["url"].split(",", 1)
                media = head[5:].split(";")[0] or "image/png"
                content.insert(0, {"type": "image", "source": {"type": "base64", "media_type": media, "data": data}})
        r = self.client.messages.create(model=model, max_tokens=4096, messages=[{"role": "user", "content": content}])
        if r.stop_reason == "refusal":
            text = "_A IA não quis descrever esta imagem._"
        else:
            text = "".join(b.text for b in r.content if b.type == "text")
        msg = type("M", (), {"content": text})()
        return type("R", (), {"choices": [type("C", (), {"message": msg})()]})()


class ClaudeClient:
    def __init__(self, key):
        import anthropic
        self.raw = anthropic.Anthropic(api_key=key, max_retries=2, timeout=120.0)
        self.chat = type("Chat", (), {"completions": _Completions(self.raw)})()


GEMINI_FALLBACK = "gemini-flash-lite-latest"


def ai_client():
    """(client, model) for the saved key, or (None, None)"""
    provider, key = os.environ.get("HAWK_AI_PROVIDER"), os.environ.get("HAWK_AI_KEY")
    if not provider or not key:
        return None, None
    if provider == "claude":
        return ClaudeClient(key), "claude-opus-5-5"
    from openai import OpenAI
    if provider == "gemini":
        # "-latest" aliases: Google retires fixed versions (gemini-2.5-flash gives 404 to new keys); a short timeout
        # because Flash can hang when Google is overloaded, then main() falls back to GEMINI_FALLBACK
        return OpenAI(api_key=key, base_url="https://generativelanguage.googleapis.com/v1beta/openai/",
                      timeout=45.0, max_retries=1), "gemini-flash-latest"
    return OpenAI(api_key=key), "gpt-4o-mini"


def check_key():
    """lists the AI's models: free, and it fails on a wrong key"""
    try:
        client, _ = ai_client()
        if client is None:
            raise RuntimeError("Nenhuma chave.")
        if isinstance(client, ClaudeClient):
            client.raw.models.list(limit=1)
        else:
            client.models.list()
        print("OK", flush=True)
    except Exception as e:
        name = e.__class__.__name__
        low = str(e).lower()
        if ("Authentication" in name or "PermissionDenied" in name or "401" in low or "403" in low
                or "api key" in low or "api_key" in low):
            msg = "A IA recusou a chave: confira se ela está certa e ativa."
        elif "Connection" in name or "Timeout" in name:
            msg = "Sem conexão com a IA. Confira a internet e tente de novo."
        elif "RateLimit" in name or "429" in low or "quota" in low or "credit" in low or "billing" in low:
            msg = "A IA aceitou a chave, mas a conta está sem créditos ou no limite de uso. Confira na conta da IA e tente de novo."
        elif "InternalServer" in name or "overloaded" in low or "500" in low or "503" in low:
            msg = "A IA está fora do ar ou sobrecarregada agora. Tente de novo em alguns minutos."
        else:
            # never the AI's own (English) message: a plain explanation, plus the code to look up
            code = re.search(r"\b([45]\d\d)\b", str(e))
            msg = "A IA não aceitou a chave. Confira se ela está certa e ativa" + (f" (erro {code.group(1)})." if code else ".")
        print(f"ERROR {msg}", flush=True)


# ---------------------------------------------------------------- metadata MarkItDown leaves out without exiftool

def image_metadata(path):
    try:
        from PIL import Image, ExifTags
        with Image.open(path) as im:
            lines = [f"- Dimensões: {im.width} × {im.height}", f"- Formato: {im.format}"]
            exif = im.getexif()
            names = {v: k for k, v in ExifTags.TAGS.items()}
            for key in ["Make", "Model", "DateTime", "Software", "Artist", "Copyright", "ImageDescription"]:
                tag = names.get(key)
                if tag is not None and exif.get(tag):
                    lines.append(f"- {key}: {exif.get(tag)}")
            try:
                sub = exif.get_ifd(0x8769)
                for key in ["DateTimeOriginal", "ExposureTime", "FNumber", "ISOSpeedRatings", "FocalLength", "LensModel"]:
                    tag = names.get(key)
                    if tag is not None and sub.get(tag):
                        lines.append(f"- {key}: {sub.get(tag)}")
            except Exception:
                pass
            return "## Metadados da imagem\n\n" + "\n".join(lines)
    except Exception:
        return ""


def audio_metadata(path):
    try:
        import mutagen
        f = mutagen.File(path, easy=True)
        if f is None:
            return ""
        lines = []
        if getattr(f, "info", None) and getattr(f.info, "length", None):
            secs = int(f.info.length)
            lines.append(f"- Duração: {secs // 60}:{secs % 60:02d}")
        for key in ["title", "artist", "album", "date", "genre", "tracknumber"]:
            if f.tags and key in f.tags:
                lines.append(f"- {key.capitalize()}: {', '.join(f.tags[key])}")
        return "## Metadados do áudio\n\n" + "\n".join(lines) if lines else ""
    except Exception:
        return ""


def main():
    src, out_dir = sys.argv[1], sys.argv[2]
    is_url = src.lower().startswith(("http://", "https://"))
    ext = "" if is_url else os.path.splitext(src)[1].lower()
    progress(4, "Abrindo o conversor")
    from markitdown import MarkItDown

    client, model = (None, None)
    if ext in (".jpg", ".jpeg", ".png", ".pptx"):
        try:
            client, model = ai_client()
        except Exception:
            client, model = None, None
    progress(15, "Buscando o vídeo" if is_url else "Descrevendo com a IA" if client else "Convertendo")
    note = ""
    result = None

    def run(with_ai):
        kw = {"llm_client": client, "llm_model": model, "llm_prompt": PROMPT} if with_ai else {}
        return MarkItDown(enable_plugins=False, **kw).convert(src, language="pt-BR")

    try:
        try:
            try:
                result = run(client is not None)
            except Exception:
                if model != "gemini-flash-latest":
                    raise
                model = GEMINI_FALLBACK  # Flash busy or slow: the lighter model answers fast
                result = run(True)
        except Exception:
            if client is None:
                raise
            # the AI failed (no internet, credit, key revoked): the file still converts, without the description
            result = run(False)
            note = "_A descrição pela IA não foi possível agora (sem internet, sem créditos ou chave inválida)._"
        text = result.text_content or ""
    except Exception:
        # an audio MarkItDown cannot transcribe: keep its metadata
        if ext not in (".mp3", ".m4a", ".wav"):
            raise
        text = audio_metadata(src)
        if not text:
            raise
        has_ff = os.path.exists(os.path.join(HERE, "ffmpeg", "ffmpeg.exe"))
        reason = "falta internet (a transcrição usa o reconhecimento de voz online) ou o áudio não tem fala reconhecível"
        if ext in (".mp3", ".m4a") and not has_ff:
            reason = "MP3 / M4A precisam do ffmpeg: instale em Extras, na janela do conversor"
        note = f"_Não foi possível transcrever a fala: {reason}._"
    if ext in (".jpg", ".jpeg", ".png"):
        meta = image_metadata(src)
        if meta and "Metadados" not in text:
            text = (text.strip() + "\n\n" + meta).strip()
    if ext in (".mp3", ".m4a", ".wav") and result is not None:
        meta = audio_metadata(src)
        if meta:
            text = (meta + "\n\n" + text).strip()
    if note:
        text = (text.strip() + "\n\n" + note).strip()
    # MarkItDown's own headings, in Portuguese
    text = text.replace("### Audio Transcript:", "### Transcrição do áudio").replace("# Description:", "## Descrição da imagem")
    progress(95, "Salvando")
    if is_url:
        title = (getattr(result, "title", None) or "").strip() if result is not None else ""
        base = safe_name(title or "YouTube " + re.sub(r"\W+", "-", src.split("v=")[-1])[:20])
    else:
        base = safe_name(os.path.splitext(os.path.basename(src))[0])
    os.makedirs(out_dir, exist_ok=True)
    path = free_path(out_dir, base)
    with open(path, "w", encoding="utf-8") as f:
        f.write(text.strip() + "\n")
    progress(100, "Pronto")
    print(f"DONE {path}", flush=True)


if __name__ == "__main__":
    if sys.argv[1:2] == ["--check-key"]:
        check_key()
        sys.exit(0)
    try:
        main()
    except Exception as e:  # one line, in plain words, for the window's error popup
        msg = str(e).strip().splitlines()[0] if str(e).strip() else e.__class__.__name__
        print(f"ERROR {msg}", flush=True)
        sys.exit(1)
