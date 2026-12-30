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
      <path d="M11 4h7M6 20h7M14.5 4l-5 16" />
    </svg>
  );
}
