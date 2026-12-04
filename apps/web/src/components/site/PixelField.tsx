/// The blue tiles in the top right of the pricing and plan pages, Paper's
/// "Pixel field": 480 by 300, 60px down, starting at the 960 column's right edge.
export function PixelField({ className = "" }: { className?: string }) {
  return (
    <svg
      aria-hidden
      viewBox="0 0 480 300"
      width="480"
      height="300"
      shapeRendering="crispEdges"
      className={`pointer-events-none ${className}`}
    >
      <path fill="#08066B" d="M380 20h20v20h-20zM420 80h20v20h-20z" />
      <path fill="#0B09A0" d="M120 0h20v20h-20zM340 0h20v20h-20zM80 20h20v20h-20zM100 20h20v20h-20zM300 20h20v20h-20zM360 20h20v20h-20zM400 40h20v20h-20zM400 80h20v20h-20zM360 120h20v20h-20zM380 140h20v20h-20zM260 260h20v20h-20z" />
      <path fill="#110ED0" d="M140 0h20v20h-20zM160 0h20v20h-20zM140 20h20v20h-20zM180 20h20v20h-20zM220 20h20v20h-20zM320 20h20v20h-20zM160 40h20v20h-20zM320 40h20v20h-20zM340 40h20v20h-20zM120 60h20v20h-20zM160 60h20v20h-20zM300 60h20v20h-20zM80 80h20v20h-20zM100 80h20v20h-20zM320 120h20v20h-20zM360 140h20v20h-20zM280 160h20v20h-20zM280 180h20v20h-20zM300 180h20v20h-20zM260 200h20v20h-20zM280 200h20v20h-20zM240 220h20v20h-20zM240 260h20v20h-20z" />
      <path fill="#1612F8" d="M220 0h20v20h-20zM240 40h20v20h-20zM280 40h20v20h-20zM300 40h20v20h-20zM140 60h20v20h-20zM200 60h20v20h-20zM220 60h20v20h-20zM260 60h20v20h-20zM120 80h20v20h-20zM220 80h20v20h-20zM300 80h20v20h-20zM340 80h20v20h-20zM140 100h20v20h-20zM300 100h20v20h-20zM260 140h20v20h-20zM300 140h20v20h-20zM240 180h20v20h-20zM260 180h20v20h-20zM240 200h20v20h-20z" />
      <path fill="#3B38FF" d="M180 60h20v20h-20zM180 80h20v20h-20zM200 80h20v20h-20zM260 80h20v20h-20zM280 80h20v20h-20zM220 100h20v20h-20zM240 100h20v20h-20zM260 100h20v20h-20zM280 100h20v20h-20zM240 120h20v20h-20zM260 120h20v20h-20zM240 160h20v20h-20zM260 160h20v20h-20z" />
    </svg>
  );
}
