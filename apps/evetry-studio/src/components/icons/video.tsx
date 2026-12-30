import { baseIconProps, type IconProps } from "./types";

export function VideoIcon({
  size = 16,
  strokeWidth = 1.8,
  filled = false,
  className,
  ...props
}: IconProps) {
  return (
    <svg {...baseIconProps(size, strokeWidth, filled)} className={className} {...props}>
      <rect x="3" y="6" width="13" height="12" rx="2" /><path d="M16 10l5-3v10l-5-3v-4Z" />
    </svg>
  );
}
