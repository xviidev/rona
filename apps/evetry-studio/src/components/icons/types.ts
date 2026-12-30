import type { ComponentType, SVGProps } from "react";

export interface IconProps extends SVGProps<SVGSVGElement> {
  size?: number | string;
  strokeWidth?: number | string;
  /** Optional filled state (useful for toggle icons like keyframe). */
  filled?: boolean;
}

export type IconComponent = ComponentType<IconProps>;

export function baseIconProps(
  size: number | string = 16,
  strokeWidth: number | string = 1.8,
  filled = false,
): SVGProps<SVGSVGElement> {
  return {
    width: size,
    height: size,
    viewBox: "0 0 24 24",
    fill: filled ? "currentColor" : "none",
    stroke: "currentColor",
    strokeWidth,
    strokeLinecap: "round",
    strokeLinejoin: "round",
    "aria-hidden": true,
  };
}
