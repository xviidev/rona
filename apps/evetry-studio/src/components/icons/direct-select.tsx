import { baseIconProps, type IconProps } from "./types";

export function DirectSelectIcon({
  size = 16,
  strokeWidth = 1.8,
  filled = false,
  className,
  ...props
}: IconProps) {
  return (
    <svg {...baseIconProps(size, strokeWidth, filled)} className={className} {...props}>
      <path d="M5 3l14 7-6 2-2 6-6-15Z" />
    </svg>
  );
}
