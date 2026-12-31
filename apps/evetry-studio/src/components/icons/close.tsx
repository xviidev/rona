import { baseIconProps, type IconProps } from "./types";

export function CloseIcon({
  size = 16,
  strokeWidth = 1.8,
  filled = false,
  className,
  ...props
}: IconProps) {
  return (
    <svg {...baseIconProps(size, strokeWidth, filled)} className={className} {...props}>
      <path d="M18.9991 19L5 5.00098" />
      <path d="M19 5L5.00092 18.999" />
    </svg>
  );
}
