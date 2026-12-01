/* [28AA-8] Marca de las ventas de prueba del piloto.
 * Guillermo aceptó que los tickets del piloto se mezclen con los reales si van
 * identificados: esta marca se imprime delante del comentario de la comanda y
 * basta con borrarla al terminar la noche. */

import { AlertTriangle } from 'lucide-react';
import { Card, CardAction, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import type { EstadoConfiguracion } from '@/hooks/useConfiguracion';
import type { CambiarCampo } from './tipos';
import { AyudaTarjeta } from '../configuracion/AyudaTarjeta';

/** El texto que se acordó con BDP para la noche del piloto. */
export const ETIQUETA_PILOTO = 'PRUEBA INTEGRACIÓN WEB–BDP – NO ES VENTA REAL';

interface EtiquetaPruebaBdpCardProps {
  config: EstadoConfiguracion;
  cambiarCampo: CambiarCampo;
}

export default function EtiquetaPruebaBdpCard({
  config,
  cambiarCampo,
}: EtiquetaPruebaBdpCardProps) {
  const activa = config.bdp_etiqueta_prueba.trim().length > 0;

  return (
    <Card>
      <CardHeader>
        <CardTitle>Marca de las ventas de prueba</CardTitle>
        <CardDescription>
          Lo que se escribe en el comentario de cada comanda enviada al terminal. Vacío, no se
          añade nada.
        </CardDescription>
        <CardAction>
          <AyudaTarjeta
            id="bdp-etiqueta-prueba"
            titulo="Marca de las ventas de prueba"
          />
        </CardAction>
      </CardHeader>
      <CardContent className="flex flex-col gap-4">
        {activa && (
          <div className="flex items-start gap-2 rounded-md border border-amber-500 bg-amber-50 p-3 text-sm dark:bg-amber-950/20">
            <AlertTriangle className="mt-0.5 size-4 text-amber-600" />
            <span>
              Activa: <strong>todas</strong> las comandas que se envíen al terminal llevarán esta
              marca, también las ventas reales. Se pone solo para el piloto y se borra al terminar.
            </span>
          </div>
        )}

        <div className="flex flex-col gap-2">
          <Label htmlFor="bdp-etiqueta-prueba">Texto de la marca</Label>
          <Input
            id="bdp-etiqueta-prueba"
            maxLength={80}
            value={config.bdp_etiqueta_prueba}
            onChange={(evento) => cambiarCampo('bdp_etiqueta_prueba', evento.target.value)}
            placeholder="Vacío = sin marca"
          />
          <p className="text-xs text-muted-foreground">
            Máximo 80 caracteres. Se imprime delante del identificador de la venta: «{ETIQUETA_PILOTO} — Glory venta …».
          </p>
        </div>

        <div className="flex flex-wrap gap-2">
          <button
            type="button"
            className="h-8 rounded-md border border-input bg-background px-3 text-sm hover:bg-muted"
            onClick={() => cambiarCampo('bdp_etiqueta_prueba', ETIQUETA_PILOTO)}
          >
            Poner la del piloto
          </button>
          <button
            type="button"
            className="h-8 rounded-md border border-input bg-background px-3 text-sm hover:bg-muted"
            onClick={() => cambiarCampo('bdp_etiqueta_prueba', '')}
          >
            Quitarla
          </button>
        </div>
      </CardContent>
    </Card>
  );
}
