export interface VideoFilmstripProps {
  thumbnailUrl: string;
  widthPx: number;
  heightPx: number;
  mediaWidth?: number | null;
  mediaHeight?: number | null;
  inPoint: number;
  speed: number;
  pxPerSec: number;
}

/**
 * Filmstrip thumbnail berulang dengan `object-cover` murni (tanpa distorsi fill/stretch).
 */
export function VideoFilmstrip({
  thumbnailUrl,
  widthPx,
  heightPx,
  mediaWidth,
  mediaHeight,
  inPoint,
  speed,
  pxPerSec,
}: VideoFilmstripProps) {
  const aspect =
    mediaWidth && mediaHeight && mediaHeight > 0 ? mediaWidth / mediaHeight : 16 / 9;
  const tileW = Math.max(
    Math.round(heightPx * 1.1),
    Math.min(Math.round(heightPx * 1.85), Math.round(heightPx * aspect))
  );
  const offsetPx = ((inPoint * speed * pxPerSec) % tileW + tileW) % tileW;
  const tileCount = Math.max(1, Math.min(80, Math.ceil((widthPx + offsetPx) / tileW) + 1));

  return (
    <div className="pointer-events-none absolute inset-0 overflow-hidden bg-[#0e0e11]">
      <div
        style={{ transform: `translate3d(${-offsetPx}px, 0, 0)` }}
        className="flex h-full w-max items-stretch"
      >
        {Array.from({ length: tileCount }, (_, i) => (
          <img
            key={i}
            src={thumbnailUrl}
            alt=""
            draggable={false}
            style={{ width: tileW, height: heightPx }}
            className="block h-full shrink-0 border-r border-black/25 object-cover"
          />
        ))}
      </div>
      <div className="pointer-events-none absolute inset-0 bg-gradient-to-b from-black/50 via-black/10 to-black/65" />
    </div>
  );
}
