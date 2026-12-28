import { useMemo, useSyncExternalStore } from "react";
import type { Schemas } from "@/lib/api";
import { t } from "@/lib/text";
import { call, Failure } from "@/lib/transport";

/** Au-delà, les modèles réduisent l'image eux-mêmes : autant ne pas l'envoyer plus grande. */
const EDGE = 2000;
const THUMB = 144;
/** Une capture reste nette en PNG. Plus lourde, c'est une photo : le JPEG suffit. */
const HEAVY = 3 << 20;
export const MOST = 10;
/** Limite de l'agent pour un fichier. */
export const HEAVIEST = 100 * 1024 * 1024;
/** Formats que l'on redessine et envoie comme image ; le reste part tel quel. */
const DRAWN = /^image\/(png|jpeg|gif|webp|heic|heif|bmp|tiff)$/;

export interface Attachment {
  key: number;
  /** Absente pour une image jointe depuis un autre appareil. */
  thumb: string | undefined;
  /** Absent tant que l'image ou le fichier n'est pas arrivé sur le serveur. */
  id: string | undefined;
  /** Présent pour un fichier qui n'est pas une image. */
  file?: { name: string; size: number | undefined; text?: Schemas["SavedFile"]["text"] };
  /** Le fichier n'est pas parti : il reste là jusqu'à ce qu'on le retire. */
  failure?: Failure;
}

const failed = (error?: unknown) =>
  new Failure("invalid_image", error instanceof Error ? error.message : undefined);

/** Images d'un collage ou d'un dépôt. Un tableur joint une image de ses cellules à leur texte : le texte l'emporte. */
export function pictures(data: DataTransfer | null): File[] {
  if (!data || (data.getData("text/plain") && data.getData("text/html"))) return [];
  return [...data.files].filter((file) => file.type.startsWith("image/"));
}

/** Pièces d'un collage ou d'un dépôt. `any` : l'agent reçoit tout type de fichier. */
export function dropped(data: DataTransfer | null, any: boolean): File[] {
  if (!any) return pictures(data);
  if (!data || (data.getData("text/plain") && data.getData("text/html"))) return [];
  return [...data.files];
}

function draw(image: ImageBitmap, edge: number, background?: string): HTMLCanvasElement {
  const scale = Math.min(1, edge / Math.max(image.width, image.height));
  const canvas = document.createElement("canvas");
  canvas.width = Math.max(1, Math.round(image.width * scale));
  canvas.height = Math.max(1, Math.round(image.height * scale));
  const context = canvas.getContext("2d");
  if (!context) throw failed();
  if (background) {
    context.fillStyle = background;
    context.fillRect(0, 0, canvas.width, canvas.height);
  }
  context.imageSmoothingQuality = "high";
  context.drawImage(image, 0, 0, canvas.width, canvas.height);
  return canvas;
}

const encode = (canvas: HTMLCanvasElement, type: string) =>
  new Promise<Blob>((done, refuse) =>
    canvas.toBlob((blob) => (blob ? done(blob) : refuse(failed())), type, 0.88),
  );

const base64 = (blob: Blob) =>
  new Promise<string>((done, refuse) => {
    const reader = new FileReader();
    reader.onload = () => done((reader.result as string).split(",", 2)[1] ?? "");
    reader.onerror = () => refuse(failed(reader.error));
    reader.readAsDataURL(blob);
  });

/** L'image est redessinée : ni lieu de prise de vue ni autre renseignement caché ne part avec elle. */
async function prepare(file: Blob): Promise<{ thumb: string; data: Promise<string> }> {
  const image = await createImageBitmap(file).catch((error: unknown) => {
    throw failed(error);
  });
  const thumb = draw(image, THUMB, "#fff").toDataURL("image/jpeg", 0.8);
  const shrink = async () => {
    const photo = file.type === "image/jpeg";
    const sharp = photo ? undefined : await encode(draw(image, EDGE), "image/png");
    const light = sharp && sharp.size <= HEAVY;
    const kept = light ? sharp : await encode(draw(image, EDGE, "#fff"), "image/jpeg");
    image.close();
    return base64(kept);
  };
  return { thumb, data: shrink() };
}

/** Dépose une image sur le serveur, pour un message ou un terminal. */
const upload = (server: string, session: string, data: string) =>
  call<Schemas["SavedImage"]>("image_send", { server, session, data });

export async function sendImage(server: string, session: string, file: Blob) {
  return upload(server, session, await (await prepare(file)).data);
}

/** Vignettes des images déjà envoyées, pour les retrouver quand une demande à la suite est modifiée. */
const thumbs = new Map<string, string>();
/** De même pour ce que l'on sait des fichiers. */
const names = new Map<string, NonNullable<Attachment["file"]>>();

interface Contents {
  images: Attachment[];
  failure: Failure | undefined;
}

/** Images prêtes à partir avec le prochain message d'une session. Elles s'envoient dès leur arrivée. */
export class Tray {
  private value: Contents = { images: [], failure: undefined };
  private listeners = new Set<() => void>();
  private count = 0;

  constructor(
    private readonly server: string,
    private readonly session: string,
  ) {}

  subscribe = (listener: () => void) => {
    this.listeners.add(listener);
    return () => void this.listeners.delete(listener);
  };
  get = () => this.value;

  private set(next: Partial<Contents>) {
    this.value = { ...this.value, ...next };
    for (const listener of this.listeners) listener();
  }

  /** `any` : un fichier qui n'est pas une image part tel quel. Sinon seules les images passent. */
  async add(files: File[], any = false): Promise<void> {
    if (files.length === 0) return;
    this.set({ failure: undefined });
    const room = Math.max(0, MOST - this.value.images.length);
    if (files.length > room) {
      this.set({ failure: new Failure(any ? "too_many_files" : "too_many_images") });
    }
    await Promise.all(
      files
        .slice(0, room)
        .map((file) => (any && !DRAWN.test(file.type) ? this.file(file) : this.one(file))),
    );
  }

  private async file(file: File): Promise<void> {
    const key = ++this.count;
    const chip = { name: file.name, size: file.size };
    this.set({
      images: [...this.value.images, { key, thumb: undefined, id: undefined, file: chip }],
    });
    const change = (next: Partial<Attachment>) =>
      this.set({
        images: this.value.images.map((one) => (one.key === key ? { ...one, ...next } : one)),
      });
    try {
      if (file.size > HEAVIEST) throw new Failure("file_too_large");
      const sent = await call<Schemas["SavedFile"]>("file_send", {
        server: this.server,
        session: this.session,
        name: file.name,
        data: await base64(file),
      });
      const kept = { name: sent.name, size: sent.size, text: sent.text };
      names.set(sent.id, kept);
      change({ id: sent.id, file: kept });
    } catch (error) {
      change({ failure: Failure.from(error) });
    }
  }

  private async one(file: File): Promise<void> {
    const key = ++this.count;
    try {
      const { thumb, data } = await prepare(file);
      this.set({ images: [...this.value.images, { key, thumb, id: undefined }] });
      const { id } = await upload(this.server, this.session, await data);
      thumbs.set(id, thumb);
      this.set({
        images: this.value.images.map((image) => (image.key === key ? { ...image, id } : image)),
      });
    } catch (error) {
      // D'un seul coup : un message qui attend cette image ne doit pas partir sans elle.
      this.set({ images: this.without(key), failure: Failure.from(error) });
    }
  }

  private without(key: number) {
    return this.value.images.filter((image) => image.key !== key);
  }

  remove(key: number) {
    this.set({ images: this.without(key) });
  }

  /** Vide le plateau et rend ce qu'il contenait. */
  take(): Attachment[] {
    const { images } = this.value;
    this.set({ images: [], failure: undefined });
    return images;
  }

  /** Images et fichiers déjà sur le serveur, prêts à repartir. */
  known(images: string[] = [], files: string[] = []): Attachment[] {
    return [
      ...images.map((id) => ({ key: ++this.count, id, thumb: thumbs.get(id) })),
      ...files.map((id) => ({
        key: ++this.count,
        id,
        thumb: undefined,
        file: names.get(id) ?? { name: t.chat.composer.file, size: undefined },
      })),
    ];
  }

  restore(images: Attachment[]) {
    this.set({ images: [...images, ...this.value.images].slice(0, MOST) });
  }
}

/** Identifiants à joindre à un message : les images d'un côté, les fichiers de l'autre. */
export function idsOf(attachments: Attachment[]) {
  const ids = (file: boolean) =>
    attachments.flatMap((one) => (Boolean(one.file) === file && one.id ? [one.id] : []));
  const files = ids(true);
  // Un agent plus ancien ne connaît pas `files` : il n'est envoyé que s'il y en a.
  return { images: ids(false), ...(files.length > 0 && { files }) };
}

const trays = new Map<string, Tray>();

export function useTray(server: string, session: string): Contents & { tray: Tray } {
  const tray = useMemo(() => {
    const key = `${server} ${session}`;
    const known = trays.get(key) ?? new Tray(server, session);
    trays.set(key, known);
    return known;
  }, [server, session]);
  return { ...useSyncExternalStore(tray.subscribe, tray.get), tray };
}
