import { baseIconProps, type IconProps } from "./types";

export function PlayIcon({
  size = 16,
  strokeWidth = 1.8,
  filled = false,
  className,
  ...props
}: IconProps) {
  return (
    <svg {...baseIconProps(size, strokeWidth, filled)} className={className} {...props}>
      <path d="M7 5l12 7-12 7V5Z" />
    </svg>
  );
}
