import { baseIconProps, type IconProps } from "./types";

export function ItalicIcon({
  size = 16,
  strokeWidth = 1.8,
  filled = false,
  className,
  ...props
}: IconProps) {
  return (
    <svg {...baseIconProps(size, strokeWidth, filled)} className={className} {...props}>
      <path d="M12 4H19" />
      <path d="M8 20L16 4" />
      <path d="M5 20H12" />
    </svg>
  );
}
