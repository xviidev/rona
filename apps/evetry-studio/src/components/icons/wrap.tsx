import { baseIconProps, type IconProps } from "./types";

export function WrapIcon({
  size = 16,
  strokeWidth = 1.8,
  filled = false,
  className,
  ...props
}: IconProps) {
  return (
    <svg {...baseIconProps(size, strokeWidth, filled)} className={className} {...props}>
      <path d="M4 6h16M4 12h12a3 3 0 1 1 0 6h-3M15 16l-2 2 2 2M4 18h5" />
    </svg>
  );
}
