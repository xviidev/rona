import { baseIconProps, type IconProps } from "./types";

export function EraserIcon({
  size = 16,
  strokeWidth = 1.8,
  filled = false,
  className,
  ...props
}: IconProps) {
  return (
    <svg {...baseIconProps(size, strokeWidth, filled)} className={className} {...props}>
      <path d="M7 20h13M5.5 16.5L15 7a2.1 2.1 0 0 1 3 0l1.5 1.5a2.1 2.1 0 0 1 0 3L11 20H7l-1.5-1.5a1.5 1.5 0 0 1 0-2Z" /><path d="M11 11l4.5 4.5" />
    </svg>
  );
}
