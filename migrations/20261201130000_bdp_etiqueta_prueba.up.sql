/* [28AA-8] Marca de las ventas de prueba del piloto.
 * Guillermo (30/11) aceptó que los tickets del piloto se mezclen con los reales
 * si van identificados: la marca viaja delante del comentario de la comanda y
 * el ticket la imprime. Vacío = ninguna marca, que es como debe quedar en
 * producción. Tope de 80 caracteres: el texto acordado mide 39 y BDP corta el
 * comentario del pedido; más largo, se truncaría y confundiría. */
ALTER TABLE configuracion_restaurante
    ADD COLUMN bdp_etiqueta_prueba VARCHAR(80) NOT NULL DEFAULT ''
        CHECK (char_length(bdp_etiqueta_prueba) <= 80);
